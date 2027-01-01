//! Monkey King engine/wire scenarios outside the VScript oracle surface:
//! Ability Draft pool, Shard alt-cast toggle (`OrderIr::ToggleAuto`), `server_admission`
//! refusal on bare ground, `reset_hero` determinism, `UnitView` Mischief disguise + fog/replay
//! projection, 15:00 Tormentor clock, HotD dominated neutral Tree Dance CD, and raw slot casts.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, Fixed, HeroId, ItemId, Order, RejectReason,
    ServerMsg, SlotId, StatusFlags as Sf, TalentSlot, Target, Team, UnitKind, UnitTemplateId, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, offset};

use dotaoss_scenarios::helpers::{arena_passive, passive_vs_pudge, rad};

#[test]
fn monkey_king_ad_draftable_kit_and_slot_count() {
    let (s, [mk, _]) = passive_vs_pudge(HeroId::MONKEY_KING, 1, &[], 250);
    let v = s.view(mk);
    assert!(v.abilities.len() <= dotaoss_proto::game_limits::MAX_ABILITY_SLOTS);

    let pool = dotaoss_core::draftable_kit(HeroId::MONKEY_KING).expect("mk ad pool");
    assert_eq!(
        pool.basics,
        [Ab::BOUNDLESS_STRIKE, Ab::TREE_DANCE, Ab::JINGU_MASTERY]
    );
    assert_eq!(pool.ultimate, Ab::WUKONGS_COMMAND);
    assert_eq!(
        dotaoss_core::draft_bundle(Ab::TREE_DANCE),
        &[Ab::PRIMAL_SPRING, Ab::PRIMAL_SPRING_EARLY]
    );
}

#[test]
fn boundless_strike_shard_alt_cast_landing_and_staff_range_clamp() {
    // Alt-cast toggle (`toggle_auto`) leaps MK along the Boundless Strike staff and clamps at 1100u
    // even when Aether Lens extends cast range to 1325.
    let (mut s, [mk, foe, far]) = arena_passive([
        rad(
            HeroId::MONKEY_KING,
            25,
            &[(Ab::BOUNDLESS_STRIKE, 4), (Ab::TREE_DANCE, 4)],
        )
        .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::AXE)
            .offset(1100, 280)
            .item(ItemId::HEART),
    ]);

    let start_pos = s.view(mk).pos;
    s.hero(mk).toggle_auto(Ab::BOUNDLESS_STRIKE);
    let alt_aim = start_pos + Vec2::from_ints(950, 0);
    s.measure(mk, |s| {
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, alt_aim)
            .until_cast();
        s.wait_until(1.5.s(), "Alt-cast Boundless Strike lands near aim", |s| {
            s.view(mk).pos.within(alt_aim, Fixed::from_int(80)) && s.view(mk).forced.is_none()
        });
    })
    .damaged(far)
    .assert_any();
    s.expect_no_effect(foe, Ef::PRIMAL_SPRING_SLOW);

    // Aether Lens (+225 cast range -> 1325) casts at +1250 without walking; leap clamps at 1100u.
    let (mut s2, [mk2, _]) =
        passive_vs_pudge(HeroId::MONKEY_KING, 1, &[(Ab::BOUNDLESS_STRIKE, 1)], -450);
    s2.hero(mk2)
        .shard()
        .item(ItemId::AETHER_LENS)
        .toggle_auto(Ab::BOUNDLESS_STRIKE);
    let start2 = s2.view(mk2).pos;
    s2.hero(mk2)
        .cast_on(Ab::BOUNDLESS_STRIKE, start2 + Vec2::from_ints(1250, 0))
        .until_cast();
    s2.wait_until(1.s(), "alt-cast stops at 1100u staff range", |s| {
        s.view(mk2).forced.is_none() && s.view(mk2).pos != start2
    });
    s2.observe(mk2)
        .pos
        .assert_eq(start2 + Vec2::from_ints(1100, 0));
}

#[test]
fn tree_dance_bare_ground_admission_and_reset_hero_determinism() {
    let (mut s, [mk, _]) = passive_vs_pudge(HeroId::MONKEY_KING, 6, &[(Ab::TREE_DANCE, 2)], 900);
    let tree = arena_east(350);
    let order = Order::Cast {
        slot: s.view(mk).ability_slot(Ab::TREE_DANCE),
        target: Target::Pos(tree),
    };
    assert_eq!(
        s.server_admission(mk, None, order, dotaoss_proto::QueueMode::Now),
        Err(RejectReason::UnknownTarget),
        "bare ground must be refused"
    );
    s.plant_tree(mk, tree);
    assert_eq!(
        s.server_admission(mk, None, order, dotaoss_proto::QueueMode::Now),
        Ok(())
    );

    let run = || {
        let (mut s, [mk, foe]) = TestServer::arena([
            rad(HeroId::MONKEY_KING, 25, &[(Ab::WUKONGS_COMMAND, 3)]),
            Seat::dire(HeroId::PUDGE)
                .east(250)
                .items([ItemId::HEART, ItemId::HEART]),
        ])
        .seed(42)
        .facing_each_other()
        .passive()
        .build();
        s.hero(mk)
            .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        s.advance(2.s());
        let hp = s.view(foe).hp;
        s.hero(mk).reset_hero();
        s.expect_no_effect(mk, Ef::WUKONGS_COMMAND_BUFF);
        (hp, s.view(mk).pos, s.view(mk).armor)
    };
    assert_eq!(run(), run(), "Monkey King simulation must be deterministic");
}

#[test]
fn mischief_projects_disguise_conceals_identity_and_hides_replay_aggro() {
    let (mut s, [mk, foe]) = passive_vs_pudge(
        HeroId::MONKEY_KING,
        10,
        &[
            (Ab::BOUNDLESS_STRIKE, 4),
            (Ab::TREE_DANCE, 4),
            (Ab::WUKONGS_COMMAND, 1),
        ],
        450,
    );
    s.hero(mk).talent(TalentSlot::of::<0>());
    let _creep = s.spawn_wave_creep_at(mk, false, ARENA_WEST + Vec2::from_ints(0, 80));

    let before = s.view_of(foe);
    let founding_id = before
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.unit)
        .expect("MK visible before Mischief");
    let (before_seen_at, before_level) = (before.players[0].seen_at, before.players[0].level);
    let before_mk_talent = before
        .talents
        .iter()
        .find(|t| t.slot == SlotId::of::<0>())
        .expect("visible enemy MK learned talents are projected");
    assert!(before_mk_talent.learned.has(TalentSlot::of::<0>()));
    assert_eq!(before_mk_talent.may_learn, None);
    assert_eq!(before_mk_talent.may_learn_attribute_bonus, None);
    assert!(
        s.view_of(mk)
            .talents
            .iter()
            .any(|t| t.slot == SlotId::of::<0>())
    );

    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.hero(mk).level(12);
    s.advance(0.1.s());

    let disguised = s.view_of(foe);
    let unit = disguised
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(ARENA_WEST, Fixed::from_int(40))
        })
        .expect("disguised MK projected as melee creep");
    assert_ne!(unit.id, founding_id, "Mischief allocates alias EntityId");
    assert!(disguised.players[0].unit.is_none());
    assert!(
        !disguised
            .talents
            .iter()
            .any(|t| t.slot == SlotId::of::<0>())
    );
    assert_eq!(
        (disguised.players[0].seen_at, disguised.players[0].level),
        (before_seen_at, before_level)
    );
    assert!(!disguised.aggro.iter().any(|a| a.unit == unit.id));

    let c = &dotaoss_core::MELEE_CREEP;
    assert_eq!(
        (
            unit.hp,
            unit.max_hp,
            unit.mana,
            unit.max_mana,
            unit.move_speed,
            unit.armor,
            unit.collision,
            unit.bound
        ),
        (
            c.max_hp,
            c.max_hp,
            c.max_mana,
            c.max_mana,
            Fixed::from_int(c.move_speed),
            Fixed::from_int(c.armor),
            Fixed::from_int(c.collision),
            Fixed::from_int(c.bound),
        )
    );

    // Moving enemy hero within 200u reveals MK's real hero identity.
    s.hero(foe).at(arena_east(190)).hold();
    let mk_id_for_foe = s.entity_of(foe, mk).expect("revealed MK visible to foe");
    let revealed = s.view_of(foe).unit(mk_id_for_foe).expect("revealed MK");
    assert_eq!(revealed.hero, Some(HeroId::MONKEY_KING));
    assert_eq!(
        revealed.template,
        UnitTemplateId::of_key("npc_dota_hero_monkey_king")
    );

    // Fog + replay parity: aggro and live level-up stay hidden under Mischief.
    let mk_spot = arena_east(450);
    let (mut sr, [axe, mk_r]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::MONKEY_KING).at(mk_spot),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    sr.hold_and_disarm_all(&[axe], 15.s());
    let _creep = sr.spawn_wave_creep_at(axe, false, mk_spot + Vec2::from_ints(-100, 0));
    sr.hero(mk_r)
        .cast(Ab::MISCHIEF)
        .until_effect(mk_r, Ef::MISCHIEF_TRANSFORM);
    sr.advance(150.ms());
    let mk_rad_id = sr
        .view_of(axe)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(mk_spot, Fixed::from_int(80))
        })
        .expect("disguised MK visible to Radiant as CreepMelee")
        .id;
    assert!(sr.view_of(axe).aggro.iter().all(|a| a.unit != mk_rad_id));
    sr.measure(axe, |s| {
        s.hero(mk_r).experience(500);
        s.advance(100.ms());
    })
    .assert_never(
        "LevelUp naming disguised MK",
        |k| matches!(k, EventKind::LevelUp { unit, .. } if *unit == mk_rad_id),
    );
    let mut projector = SideProjector::for_replay(Team::Radiant);
    let leaked_aggro = sr.replay_records().into_iter().any(|record| {
        let Some(ServerMsg::Tick(rec)) = projector.project_record(&record) else {
            return false;
        };
        let view = &rec.view;
        view.aggro.iter().any(|agg| {
            view.unit(agg.unit)
                .is_some_and(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        })
    });
    assert!(
        !leaked_aggro,
        "TeamProjector must strip AggroView from Mischief-disguised MK"
    );
}

#[test]
fn primal_spring_early_point_order_and_transfiguration_ult_slot() {
    let (mut s, [mk, foe]) = passive_vs_pudge(HeroId::MONKEY_KING, 15, &[(Ab::TREE_DANCE, 4)], 600);
    let tree = arena_east(220);
    s.plant_tree(mk, tree);
    let target = s.view(foe).pos;
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.hero(mk).cast_on(Ab::PRIMAL_SPRING, target);
    s.wait_until(0.6.s(), "Primal Spring channeling", |s| {
        s.view(mk).is_channeling()
    });
    s.advance(0.25.s());
    let early_slot = s.view(mk).ability_slot(Ab::PRIMAL_SPRING_EARLY);
    s.hero(mk).order(Order::Cast {
        slot: early_slot,
        target: Target::Pos(tree),
    });
    s.wait_until(0.2.s(), "early release ends channel", |s| {
        !s.view(mk).is_channeling()
    });
    s.wait_until(1.5.s(), "MK lands at original target", |s| {
        s.view(mk).forced.is_none() && s.view(mk).pos.within(target, Fixed::from_int(64))
    });

    // Transfiguration uses the ultimate button slot targeted on a ring soldier position.
    s.hero(mk)
        .learn(Ab::WUKONGS_COMMAND, 3)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    let ult_slot = s.view(mk).ability_slot(Ab::WUKONGS_COMMAND);
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    // The ring starts in the north.
    let soldier_spot = offset(ARENA_WEST, 0, 300);
    assert_eq!(s.view(mk).ability_slot(Ab::TRANSFIGURATION), ult_slot);
    s.wait_ready(mk, Ab::TRANSFIGURATION);
    s.hero(mk).order(Order::Cast {
        slot: ult_slot,
        target: Target::Pos(soldier_spot),
    });
    s.wait_effect(mk, Ef::TRANSFIGURATION_HIDDEN);
    s.observe(mk).pos.assert_eq(soldier_spot);
    s.expect_status(mk, Sf::INVULNERABLE);
}

#[test]
fn controlled_ghost_damage_locks_monkey_kings_tree_dance() {
    let (mut s, [axe, mk]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::MONKEY_KING)
            .east(250)
            .learn(Ab::TREE_DANCE, 1),
    ])
    .seed(3)
    .master_key([3; 32])
    .build();
    let at = arena_east(200);
    let ghost = s.spawn_demo_neutral_at(axe, NeutralKind::Ghost, at);
    s.hero(axe)
        .at(at + Vec2::from_ints(40, 0))
        .face_toward(at)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, ghost)
        .until_cast_within(1.s());
    let is_dom = |u: &dotaoss_proto::UnitView| {
        u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
    };
    s.wait_until(1.s(), "Ghost converted", |s| {
        s.find_unit(axe, is_dom).is_some()
    });
    let dom = s.require_unit(axe, is_dom);
    let gpos = s.unit_view(dom).pos;
    s.disarm_all(&[axe, mk], 10.s());
    s.hero(mk).at(gpos + Vec2::from_ints(220, 0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE),
        Duration::ZERO
    );
    s.unit(dom).attack(mk).until_hit_within(3.s());
    assert_eq!(s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE), 3.s());
}

#[test]
fn monkey_king_boundless_strike_hits_tormentor() {
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .learn(Ab::BOUNDLESS_STRIKE, 1)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(900);
    s.advance(200.ms());
    let tpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned at 15:00")
        .pos;
    s.hero(mk).at(tpos + Vec2::from_ints(-250, 0)).stop();
    s.advance(150.ms());
    let tormentor = s.require_unit(mk, |u| u.kind == UnitKind::Tormentor);
    s.measure(mk, |s| {
        s.hero(mk).cast_on(Ab::BOUNDLESS_STRIKE, tpos).until_cast();
        s.advance(1.s());
    })
    .damaged(tormentor)
    .by_ability(Ab::BOUNDLESS_STRIKE)
    .assert_any();
}

fn held_radiant(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn sturdy(hero: HeroId) -> Seat {
    dire(hero).level(25).items([ItemId::HEART; 2])
}

/// Live: four blows on a tower carry the bonus damage and use the charges up; the fifth is plain.
#[test]
#[ignore = "pv3 RED: blows on a tower spend no charge of Jingu Mastery"]
fn jingu_mastery_charges_are_spent_on_a_tower() {
    let (mut s, [king, foe]) = TestServer::arena([
        held_radiant(HeroId::MONKEY_KING)
            .level(12)
            .learn(Ab::JINGU_MASTERY, 4),
        sturdy(HeroId::AXE).east(200),
    ])
    .build();
    s.all_vision(true);
    for _ in 0..4 {
        s.hero(king).attack(foe).until_hit_on(foe);
    }
    s.observe(king)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();
    let tower = s.nearest_tower(king, Team::Dire, ARENA_WEST);
    let at = s.unit_view(tower).pos;
    s.hero(king)
        .at(at - Vec2::from_ints(260, 0))
        .invulnerable(true);
    for _ in 0..4 {
        s.hero(king).attack(tower).until_hit_on(tower);
    }
    s.advance(0.1.s());
    s.observe(king)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();
}
