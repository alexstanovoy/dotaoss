//! Legacy non-VScript-exportable Kez tests preserved in full (HUD ability bar, WTF/respawn,
//! stale queued slot EmptySlot, Ability Draft, Iron Branch/map trees, allied creep deny & enemy tower,
//! Battle Fury cleave, Rubick Spell Steal, vision_radius).

use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId,
    Order, OutgoingOrder, RejectReason, SlotId, StatusFlags, Target, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer,
    arena_east, arena_offset,
};

fn kez_duel(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::PUDGE).east(dx).passive(),
    ])
    .build();
    s.hero(foe).root_self(40.s());
    (s, [kez, foe])
}

fn switch_discipline(s: &mut TestServer, kez: SeatHandle) {
    s.hero(kez)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
}

fn ad_kits(q: Ab) -> Vec<DraftedKit> {
    vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [q, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ]
}

#[test]
fn kez_legacy_hud_wtf_respawn_and_stale_queued_slot() {
    let (mut s, [kez, foe]) = kez_duel(500);

    let shown_kat = s.view(kez).ability_bar();
    assert_eq!(
        shown_kat[..6],
        [
            Ab::ECHO_SLASH,
            Ab::GRAPPLING_CLAW,
            Ab::KAZURAI_KATANA,
            Ab::SWITCH_DISCIPLINE,
            Ab::EMPTY,
            Ab::RAPTOR_DANCE,
        ]
    );
    assert!(shown_kat.len() <= MAX_ABILITY_SLOTS);
    let kat_at = s.view(kez).attack_time;
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(225));

    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let shown_sai = s.view(kez).ability_bar();
    assert_eq!(
        shown_sai[..6],
        [
            Ab::FALCON_RUSH,
            Ab::TALON_TOSS,
            Ab::SHODO_SAI,
            Ab::SWITCH_DISCIPLINE,
            Ab::EMPTY,
            Ab::RAVENS_VEIL,
        ]
    );
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));
    assert!(s.view(kez).attack_time < kat_at);

    s.wtf(true);
    s.hero(kez)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    assert_eq!(
        s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left(),
        dotaoss_proto::Ticks::ZERO
    );
    s.wtf(false);

    // Discipline persists across death & respawn (Switch to Sai first).
    switch_discipline(&mut s, kez);
    s.die_and_respawn(kez, foe, ARENA_WEST);
    assert_eq!(s.view(kez).ability_bar()[0], Ab::FALCON_RUSH);
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));

    // Stale queued Katana slot click rejected with EmptySlot.
    let (mut sq, [kq, _]) = kez_duel(500);
    sq.hero(kq).move_to(arena_offset(-100, 0));
    sq.hero(kq).order_queued(Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    });
    sq.hero(kq).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let empty: [&[OutgoingOrder]; 2] = [&[], &[]];
    assert!(
        (0..45).any(|_| sq.step_orders_raw(&empty)[kq.index()].contains(&RejectReason::EmptySlot)),
        "stale queued Katana click must be rejected with EmptySlot"
    );
    sq.expect_no_effect(kq, Ef::FALCON_RUSH);
}

#[test]
fn kez_legacy_trees_deny_tower_cleave_rubick_vision_and_ability_draft() {
    // 1. Echo Slash & Grappling Claw fell Iron Branch trees and map trees.
    let tree_at = arena_offset(32, 24);
    let (mut s, [kez, _]) = kez_duel(1500);
    s.plant_tree(kez, tree_at);
    s.hero(kez)
        .at(tree_at + Vec2::from_ints(-550, 0))
        .face_toward(tree_at)
        .stop();
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.advance(1.s());
    assert!(s.view_of(kez).planted_trees.is_empty());

    s.plant_tree(kez, tree_at);
    s.hero(kez).at(tree_at + Vec2::from_ints(-500, 0)).stop();
    s.hero(kez)
        .cast_on(Ab::GRAPPLING_CLAW, tree_at)
        .until_cast();
    s.advance(1.5.s());
    assert!(
        !s.view_of(kez)
            .planted_trees
            .iter()
            .any(|t| t.pos == tree_at)
    );

    let (tree_idx, map_tree) = s
        .map_trees()
        .iter()
        .copied()
        .enumerate()
        .find(|(_, t)| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(kez)
        .refresh()
        .at(map_tree + Vec2::from_ints(-400, 0))
        .face_toward(map_tree)
        .hold()
        .cast_on(Ab::GRAPPLING_CLAW, map_tree)
        .until_cast();
    s.advance(1.5.s());
    assert!(s.view(kez).pos.distance_squared(map_tree) <= Fixed::from_int(10).squared_raw());
    assert!(s.view_of(kez).felled_trees.contains(&(tree_idx as u32)));

    // 2. Allied creep deny & enemy tower open NO Kazurai bleed.
    let (mut sc, [kc, _]) = kez_duel(1500);
    let ally_creep = sc.spawn_demo_melee_creep(kc, Team::Radiant, arena_east(120));
    sc.unit(ally_creep).root_self(15.s()).disarm_self(15.s());
    sc.hero(kc).damage_on(ally_creep, 350, DamageKind::Pure);
    sc.hero(kc).attack(ally_creep).until_hit();
    sc.hero(kc).stop();
    if let Some(cv) = sc.try_unit_view(ally_creep) {
        assert!(!cv.has_effect(Ef::KAZURAI_BLEED));
    }
    let tower = sc.nearest_tower(kc, Team::Dire, ARENA_WEST);
    let tower_pos = sc.unit_view(tower).pos;
    sc.hero(kc)
        .invulnerable(true)
        .at(tower_pos - Vec2::from_ints(180, 0));
    let m_tw = sc.checkpoint();
    sc.hero(kc).attack(tower);
    sc.wait_until(2.s(), "Kez hits tower", |s| {
        s.events_for(kc).since(m_tw).damaged(tower).any()
    });
    sc.hero(kc).stop();
    sc.expect_no_effect(tower, Ef::KAZURAI_BLEED);

    // 3. Raptor Dance does not cleave through Battle Fury.
    let (mut sbf, [kbf, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .max_abilities()
            .item("item_bfury"),
        Seat::dire(HeroId::AXE).east(325),
        Seat::dire(HeroId::SVEN).east(550),
    ])
    .build();
    let log = sbf.measure(kbf, |s| {
        s.hero(kbf).cast(Ab::RAPTOR_DANCE);
        s.advance(4.s());
    });
    log.damaged(axe).by_ability(Ab::RAPTOR_DANCE).assert_any();
    log.damaged(sven).by_item("item_bfury").assert_none();

    // 4. Shodo Sai parry cancel leaves SHODO_SAI stealable by Rubick & passive crits without mark.
    let (mut sr, [kr, rub]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::RUBICK)
            .east(600)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
    ])
    .build();
    switch_discipline(&mut sr, kr);
    sr.hero(kr)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    assert_eq!(sr.view(kr).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    sr.hero(kr).cast(Ab::SHODO_SAI_PARRY_CANCEL).until_cast();
    assert_eq!(sr.view(kr).ability_bar()[2], Ab::SHODO_SAI);
    sr.hero(rub).cast_on(Ab::SPELL_STEAL, kr).until_cast();
    sr.wait_until(1.5.s(), "Rubick steals Shodo Sai", |s| {
        s.view(rub).try_ability(Ab::SHODO_SAI).is_some()
    });

    // 5. Passive Shodo Sai crits without applying SHODO_SAI_MARK or stun.
    let (mut sp, [kp, ap]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(19)
            .max_abilities()
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(21)
            .item("item_heart")
            .passive(),
    ])
    .build();
    sp.hero(kp).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    sp.advance(100.ms());
    let mark = sp.checkpoint();
    sp.hero(kp).attack(ap);
    assert!(!sp.wait_until_opt(8.s(), |s| {
        s.view(ap).has_effect(Ef::SHODO_SAI_MARK) || s.view(ap).is_stunned()
    }));
    sp.events_for(kp)
        .since(mark)
        .damaged(ap)
        .critical()
        .assert_any();

    // 6. Ability Draft paired Sai action & no hidden Shodo Sai.
    let (mut sad, [had, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(ad_kits(Ab::ECHO_SLASH))
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::ECHO_SLASH, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
        ])
        .build();
    let shown = sad.view(had).ability_bar();
    assert!(
        shown.contains(&Ab::ECHO_SLASH)
            && shown.contains(&Ab::FALCON_RUSH)
            && !shown.contains(&Ab::SWITCH_DISCIPLINE)
    );
    sad.hero(had).cast(Ab::ECHO_SLASH).until_cast();
    assert_eq!(
        sad.view(had).ability(Ab::ECHO_SLASH).cooldown_left(),
        dotaoss_proto::Ticks::new(21 * 30)
    );
    let _ = StatusFlags::STUNNED;
}

/// Kez of level 20 facing an enemy Lion, who as a ranged hero blocks no attack damage.
fn kez_and_lion(east: i32, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).skills(skills),
        Seat::dire(HeroId::LION)
            .east(east)
            .level(20)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(300.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: Raptor Dance takes its share of max health from Roshan too"]
fn raptor_dance_takes_no_share_of_roshans_health() {
    let (mut s, [kez, _]) = kez_and_lion(700, &[(Ab::RAPTOR_DANCE, 3)]);
    let (roshan, at) = s.find_roshan_in_pit(kez);
    s.hero(kez).at(at + Vec2::from_ints(-250, 0));
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE).until_cast_within(3.s());
    s.advance(66.ms());
    // One slash: 150 on 30 armor, 150 / 2.8 = 53.6.
    s.observe_damage_since(mark, roshan)
        .by_ability(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data("the base damage alone", 53..=54));
}
