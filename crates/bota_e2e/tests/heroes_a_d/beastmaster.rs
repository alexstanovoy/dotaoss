//! End-to-end causal tests for Beastmaster.

use bota_core::{NeutralAbility, NeutralKind, exact_attack_speed};
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    ProjectileModel, SlotId, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, dist_units,
    east, offset,
};

use super::support::{
    ab_dmg, ab_hits, assert_cast_on_refused, assert_cast_refused, duel, fx, vs_pudge,
};

fn bm(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BEASTMASTER, dx, lvl, skills)
}

fn summons_by(s: &TestServer, b: SeatHandle, ab: Ab) -> Vec<UnitHandle> {
    s.find_units(b, |u| {
        u.summoned_by == Some(Inflictor::Ability(ab)) && u.hp > 0
    })
}

fn find_thunderhide(s: &TestServer, b: SeatHandle) -> UnitHandle {
    let h = summons_by(s, b, Ab::SUMMON_THUNDERHIDE);
    assert_eq!(h.len(), 1, "expected 1 Thunderhide");
    h[0]
}

#[test]
fn beastmaster_l1_stats_inner_beast_aura_scaling_break_and_talents() {
    let (mut s, [b, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::rad(HeroId::LION).offset(125, 40),
    ])
    .build();
    s.advance(200.ms());
    let v = s.view(b);
    assert_eq!((v.move_speed, v.attack_range), (fx(305), fx(150)));
    assert!(v.has_effect(Ef::INNER_BEAST));
    let as1 = exact_attack_speed(&v);
    s.expect_no_effect(ally, Ef::INNER_BEAST);

    // L10: +27 AS from Inner Beast + 20.7 from AGI = +47.7.
    s.hero(b).level(10);
    s.advance(200.ms());
    assert!(
        (exact_attack_speed(&s.view(b)) - as1 - Fixed::from_ratio(477, 10))
            .abs()
            .raw
            < 128
    );

    s.break_passives(b, 4.s());
    s.wait_effect_end(b, Ef::INNER_BEAST);
    s.wait_status_end(b, StatusFlags::BROKEN);

    s.hero(b).level(25);
    let (ms0, hp0) = (s.view(b).move_speed, s.view(b).max_hp);
    s.hero(b).talent(TalentSlot(3)).talent(TalentSlot(4));
    assert_eq!(
        (s.view(b).move_speed, s.view(b).max_hp),
        (ms0 + fx(15), hp0 + 300)
    );
}

#[test]
fn beastmaster_wild_axes_boomerang_trees_amp_shard_bkb_and_l25_cd() {
    let (mut s, [b, foe]) = bm(450, 25, &[(Ab::WILD_AXES, 4)]);
    s.hero(foe).level(25).set_pools(100, 100);
    s.plant_tree(b, arena_east(225));
    let (trees0, fpos) = (s.view_of(b).planted_trees.len(), s.view(foe).pos);
    s.hero(b).cast_on(Ab::WILD_AXES, fpos).until_hit_on(foe);
    assert!(s.view_of(b).planted_trees.len() < trees0);
    s.expect_effect(foe, Ef::WILD_AXES_AMP);

    // L10L + Shard applies WILD_AXES_AMP on attack.
    s.hero(b).talent(TalentSlot(0)).shard();
    s.activate_lotus(foe);
    s.wait_effect_end(foe, Ef::WILD_AXES_AMP);
    s.hero(b)
        .at(east(fpos, -120))
        .attack(foe)
        .until_effect(foe, Ef::WILD_AXES_AMP)
        .hold()
        .at(ARENA_WEST);

    // L25R (0s CD), still cannot recast while axes are in flight.
    s.hero(b)
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .cast_on(Ab::WILD_AXES, fpos)
        .until_cast();
    assert!(s.view(b).ability_ready(Ab::WILD_AXES));
    assert_cast_on_refused(&mut s, b, Ab::WILD_AXES, fpos, 0.3.s());

    s.advance(2.5.s());
    s.activate_bkb(foe);
    s.hero(b).cast_on(Ab::WILD_AXES, fpos).until_hit_on(foe);
}

#[test]
fn beastmaster_summon_razorback_boar_poison_and_cap() {
    let (mut s, [b, foe]) = bm(250, 10, &[(Ab::SUMMON_RAZORBACK, 4)]);
    assert_eq!(s.view(foe).move_speed, fx(280));
    for _ in 0..3 {
        s.hero(b)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_RAZORBACK)
            .until_cast();
    }
    let boars = summons_by(&s, b, Ab::SUMMON_RAZORBACK);
    assert_eq!(boars.len(), 2);
    s.unit(boars[0])
        .attack(foe)
        .until_effect(foe, Ef::BOAR_POISON);
    assert!(
        (s.view(foe).move_speed - Fixed::from_ratio(924, 5))
            .abs()
            .raw
            < 64
    );
}

#[test]
fn beastmaster_summon_raptor_dives_roots_and_cap() {
    let (mut s, [b, foe]) = bm(2500, 10, &[(Ab::SUMMON_RAPTOR, 4)]);
    s.hero(b).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.wait_until(2.s(), "2 Raptors", |s| {
        summons_by(s, b, Ab::SUMMON_RAPTOR).len() == 2
    });

    let dmg = s
        .measure(b, |s| {
            s.hero(foe).at(arena_east(300)).hold();
            s.wait_effect(foe, Ef::RAPTOR_ROOT);
        })
        .damaged(foe)
        .total();
    assert!(dmg > 0);

    s.hero(foe).at(arena_east(2500)).hold();
    for _ in 0..3 {
        s.hero(b)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_RAPTOR)
            .until_cast();
    }
    s.advance(1.5.s());
    assert_eq!(summons_by(&s, b, Ab::SUMMON_RAPTOR).len(), 4);
}

#[test]
fn beastmaster_scepter_thunderhide_order_pulses_drum_and_resummon_lock() {
    let (mut s, [b, foe]) = bm(170, 10, &[]);
    s.hero(b).scepter();
    s.hero(foe).level(30).set_pools(100, 100);
    assert_eq!(
        s.view(b).ability_bar(),
        [
            Ab::WILD_AXES,
            Ab::SUMMON_RAZORBACK,
            Ab::SUMMON_RAPTOR,
            Ab::SUMMON_THUNDERHIDE,
            Ab::PRIMAL_ROAR
        ]
    );

    s.hero(b).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = find_thunderhide(&s, b);
    s.unit(hide).hold();
    let hv = s.unit_view(hide);
    assert_eq!(
        (
            hv.kind,
            hv.max_hp,
            hv.max_mana,
            hv.magic_resist,
            hv.abilities[0].id
        ),
        (
            UnitKind::Summon,
            2100,
            400,
            Fixed::from_ratio(3, 10),
            NeutralAbility::Slam.id()
        )
    );

    let (hp0, dmg0) = (s.view(b).max_hp, s.view(b).attack_damage);
    s.hero(b).attack(foe);
    s.unit(hide).attack(foe);
    s.wait_stacks(b, Ef::THUNDERHIDE_DRUM, 2);
    s.hero(b).hold();
    s.unit(hide).hold();
    assert!(s.view(b).max_hp > hp0 && s.view(b).attack_damage > dmg0);

    let slam = NeutralAbility::Slam.id();
    s.wait_ready(hide, slam);
    let m = s.checkpoint();
    s.unit(hide).cast(slam).until_cast();
    s.wait_until(1.5.s(), "3 Slam pulses", |s| {
        ab_hits(s, b, m, foe, slam).len() >= 3
    });
    assert_eq!(ab_hits(&s, b, m, foe, slam), [117, 117, 117]);
    assert!(s.unit_view(hide).mana < 355);
    assert!(
        (s.view(foe)
            .effect_duration(Ef::THUNDERHIDE_SLAM)
            .unwrap()
            .as_secs_f64()
            - 2.0)
            .abs()
            < 0.1
    );

    // Hero damage locks resummon for 3.0s.
    s.hero(foe).attack(hide).until_hit_on(hide);
    s.hero(b)
        .control(foe, ControlKind::Disarm, 10.s())
        .refresh_hero(true, true);
    s.hero(foe).hold();
    assert_cast_refused(&mut s, b, Ab::SUMMON_THUNDERHIDE, 0.3.s());
    assert_eq!(find_thunderhide(&s, b).id(), hide.id());
    s.advance(3.1.s());
    s.hero(b).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    assert_ne!(find_thunderhide(&s, b).id(), hide.id());
}

#[test]
fn beastmaster_primal_roar_bkb_pierce_knockback_haste_lotus_and_reset() {
    let (mut s, [b, foe, sec, imm, puck]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(25)
            .learn(Ab::PRIMAL_ROAR, 3)
            .held(),
        Seat::dire(HeroId::PUDGE).east(450).held(),
        Seat::dire(HeroId::LION).offset(225, 20).held(),
        Seat::dire(HeroId::LION).offset(250, -50).held(),
        Seat::dire(HeroId::PUCK)
            .offset(260, 90)
            .level(7)
            .learn(Ab::PHASE_SHIFT, 4),
    ])
    .build();
    s.activate_bkb(foe);
    s.activate_bkb(imm);
    s.hero(foe).hold();
    s.hero(imm).hold();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    assert!(s.view(puck).is_out_of_game());

    let (ppos, php, spos, ipos) = (
        s.view(puck).pos,
        s.view(puck).hp,
        s.view(sec).pos,
        s.view(imm).pos,
    );
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.advance(0.3.s());

    assert!(s.view(foe).is_stunned());
    assert_eq!(
        (
            ab_dmg(&s, b, m, foe, Ab::PRIMAL_ROAR),
            ab_dmg(&s, b, m, sec, Ab::PRIMAL_ROAR)
        ),
        (88, 218)
    );
    s.expect_effect(sec, Ef::PRIMAL_ROAR_SLOW);
    s.expect_effect(b, Ef::PRIMAL_ROAR_SPEED);
    assert!(dist_units(s.view(sec).pos, spos) > 0);
    assert_eq!((s.view(puck).pos, s.view(puck).hp), (ppos, php));
    s.expect_no_effect(puck, Ef::PRIMAL_ROAR_SLOW);

    assert!(dist_units(s.view(imm).pos, ipos) > 0 && ab_dmg(&s, b, m, imm, Ab::PRIMAL_ROAR) > 0);
    assert_eq!(
        s.view(imm)
            .effect(Ef::PRIMAL_ROAR_SLOW)
            .unwrap()
            .effective_controls,
        0
    );

    // Lotus Orb reflection hits Beastmaster once for 202 and stuns him.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(b).refresh_hero(true, true);
    s.activate_lotus(foe);
    let mr = s.checkpoint();
    s.hero(b).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert!(s.view(b).is_stunned());
    assert_eq!(ab_dmg(&s, b, mr, b, Ab::PRIMAL_ROAR), 202);

    // L15L (+200 range: 600 -> 800) verified causally from 750u.
    s.wait_status_end(b, StatusFlags::STUNNED);
    s.hero(b).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(arena_east(750)).hold();
    s.hero(b).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert!(s.view(b).pos.x > ARENA_WEST.x);
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(b)
        .at(ARENA_WEST)
        .talent(TalentSlot(2))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(750)).hold();
    // Where the teleport cleared him a spot: the units the earlier roars knocked about may
    // stand near the arena's west end.
    let start = s.view(b).pos;
    s.hero(b).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert_eq!(s.view(b).pos, start);
    s.hero(b).reset_hero();
}

#[test]
fn each_wild_axe_hits_every_victim_once_in_a_crowd() {
    let (mid, target) = (
        Vec2::from_ints(8192, 8192),
        east(Vec2::from_ints(8192, 8192), 450),
    );
    let (mut s, [b, _]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .at(mid)
            .level(7)
            .learn(Ab::WILD_AXES, 1),
        Seat::dire(HeroId::PUDGE).at(target),
    ])
    .passive()
    .build();
    let victims: Vec<_> = (0..20)
        .map(|i| {
            let c = s.spawn_demo_melee_creep(
                b,
                Team::Dire,
                offset(target, (i % 5) * 15 - 30, (i / 5) * 15 - 22),
            );
            s.hero(b).control(c, ControlKind::Disarm, 30.s());
            s.unit(c).hold();
            c
        })
        .collect();
    s.hero(b).cast_on(Ab::WILD_AXES, target).until_cast();
    s.advance(2.s());
    for v in victims {
        assert_eq!(s.unit_view(v).effect_stacks(Ef::WILD_AXES_AMP), Some(2));
    }
}

#[test]
fn thunderhide_keeps_hero_attack_class_and_a_lizard_missile() {
    let (mut s, [b, foe]) = bm(350, 10, &[]);
    s.hero(b)
        .scepter()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = find_thunderhide(&s, b);
    let siege = s.spawn_demo_lane_creep(
        b,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(200),
    );
    let melee = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(80));
    s.unit(siege).hold();

    s.unit(hide).attack(foe);
    s.wait_until(2.s(), "Thunderhide projectile", |s| {
        s.view_of(b)
            .projectiles
            .iter()
            .any(|p| p.model == Some(ProjectileModel::Neutral(NeutralKind::BigThunderLizard.id())))
    });

    let sh = s
        .unit(hide)
        .attack(siege)
        .until_hit_on(siege)
        .amounts_on(siege)[0];
    assert!(sh <= s.unit_view(hide).attack_damage * 60 / 100);
    let mh = s
        .unit(melee)
        .attack(hide)
        .until_hit_on(hide)
        .amounts_on(hide)[0];
    assert!(mh < s.unit_view(melee).attack_damage);
}

#[test]
fn thunderhide_drum_neither_stacks_nor_refreshes_for_its_owner_outside_radius() {
    let (mut s, [b, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER).level(10).scepter(),
        Seat::dire(HeroId::PUDGE).east(140).held(),
        Seat::dire(HeroId::SVEN).east(1500).held(),
    ])
    .build();
    s.hero(b).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = find_thunderhide(&s, b);
    s.unit(hide).at(arena_east(1300)).hold();

    s.hero(b).attack(foe1).until_hit_on(foe1);
    s.hero(b).hold();
    s.expect_no_effect(hide, Ef::THUNDERHIDE_DRUM);
    s.expect_no_effect(b, Ef::THUNDERHIDE_DRUM);

    s.unit(hide).attack(foe2).until_hit_on(foe2);
    s.unit(hide).hold();
    s.expect_effect(hide, Ef::THUNDERHIDE_DRUM);
    s.expect_no_effect(b, Ef::THUNDERHIDE_DRUM);
}

#[test]
fn beastmaster_damage_talent_respects_break_illusions_and_nonattackers() {
    let (mut s, [b, _]) = bm(
        1800,
        20,
        &[(Ab::SUMMON_RAZORBACK, 4), (Ab::SUMMON_RAPTOR, 1)],
    );
    s.hero(b)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast();
    let (ill, boar, raptor) = (
        s.spawn_manta_illusions(b)[0],
        summons_by(&s, b, Ab::SUMMON_RAZORBACK)[0],
        summons_by(&s, b, Ab::SUMMON_RAPTOR)[0],
    );
    let d0 = [
        s.view(b).attack_damage,
        s.unit_view(boar).attack_damage,
        s.unit_view(raptor).attack_damage,
        s.unit_view(ill).attack_damage,
    ];
    s.hero(b).talent(TalentSlot(5));
    assert_eq!(
        [
            s.view(b).attack_damage,
            s.unit_view(boar).attack_damage,
            s.unit_view(raptor).attack_damage,
            s.unit_view(ill).attack_damage
        ],
        [d0[0] + 30, d0[1] + 30, 0, d0[3]]
    );
    s.break_passives(b, 4.s());
    s.break_passives(boar, 4.s());
    assert_eq!(
        (s.view(b).attack_damage, s.unit_view(boar).attack_damage),
        (d0[0], d0[1])
    );
}

#[test]
fn losing_summon_thunderhide_retires_its_existing_ancient() {
    let (mut s, [b, foe]) = bm(
        400,
        18,
        &[
            (Ab::WILD_AXES, 4),
            (Ab::SUMMON_RAZORBACK, 4),
            (Ab::SUMMON_RAPTOR, 4),
        ],
    );
    s.hero(b)
        .item("item_ultimate_scepter")
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = find_thunderhide(&s, b);
    s.unit(hide)
        .attack(foe)
        .until_effect(b, Ef::THUNDERHIDE_DRUM);

    s.hero(b).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.wait_gone(hide);
    s.expect_no_effect(b, Ef::THUNDERHIDE_DRUM);
    assert!(
        !summons_by(&s, b, Ab::SUMMON_RAZORBACK).is_empty()
            && !summons_by(&s, b, Ab::SUMMON_RAPTOR).is_empty()
    );

    s.hero(b).suicide();
    s.wait_death(b);
    assert!(
        !summons_by(&s, b, Ab::SUMMON_RAZORBACK).is_empty()
            && !summons_by(&s, b, Ab::SUMMON_RAPTOR).is_empty()
    );
    s.hero(b).reset_hero();
    assert!(s.summons_of(b).is_empty());
}

#[test]
fn beastmaster_shard_wild_axes_attack_duration_accounts_for_status_resistance() {
    let (mut s, [b, ursa]) = duel(
        HeroId::BEASTMASTER,
        HeroId::URSA,
        130,
        7,
        &[(Ab::WILD_AXES, 1)],
    );
    s.hero(b).shard();
    s.hero(ursa)
        .level(6)
        .learn(Ab::URSA_ENRAGE, 1)
        .cast(Ab::URSA_ENRAGE)
        .until_cast();
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(1, 2));
    s.hero(b).attack(ursa).until_effect(ursa, Ef::WILD_AXES_AMP);
    let dur = s.view(ursa).effect_duration(Ef::WILD_AXES_AMP).unwrap();
    assert!((dur.as_secs_f64() - 5.0).abs() < 0.15, "got {dur:?}");
}

#[test]
fn thunderhide_is_a_creep_hero_refused_by_holy_persuasion_and_hand_of_midas() {
    assert!(bota_core::heroes::beastmaster::THUNDERHIDE_UNIT.is_creep_hero());
    let (mut s, [b, chen]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER).level(18).scepter(),
        Seat::dire(HeroId::CHEN)
            .east(300)
            .level(18)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .items([ItemId::HAND_OF_MIDAS, ItemId::HELM_OF_THE_OVERLORD]),
    ])
    .build();
    s.hero(b).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = find_thunderhide(&s, b);
    assert_cast_on_refused(&mut s, chen, Ab::HOLY_PERSUASION, hide, 0.3.s());
    s.hero(chen).use_item_on(ItemId::HAND_OF_MIDAS, hide);
    s.advance(0.3.s());
    s.hero(chen).use_item_on(ItemId::HELM_OF_THE_OVERLORD, hide);
    s.advance(0.3.s());
    let hv = s.unit_view(hide);
    assert!(hv.hp > 0 && hv.team == Team::Radiant && hv.owner == Some(SlotId(b.index() as u8)));
}

#[test]
fn raptors_turn_invisible_with_a_shadow_bladed_beastmaster() {
    let (mut s, [b, lion]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            Seat::rad(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .learn(Ab::SUMMON_RAPTOR, 1)
                .item(ItemId::SHADOW_BLADE),
            Seat::dire(HeroId::LION).east(-500),
        ])
        .build();
    s.hero(b).cast(Ab::SUMMON_RAPTOR).until_cast();
    let seen = |s: &TestServer| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .count()
    };
    s.wait_until(2.s(), "Lion sees raptors", |s| seen(s) > 0);
    s.hero(b).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_until(3.s(), "Shadow Blade hides BM + Raptors", |s| {
        s.entity_of(lion, b).is_none() && seen(s) == 0
    });
}

#[test]
fn beastmaster_primal_roar_shove_pierces_debuff_immunity() {
    let (mut s, [b, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(6)
            .learn(Ab::PRIMAL_ROAR, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(350).passive(),
        Seat::dire(HeroId::LION).offset(180, 20).held(),
    ])
    .build();
    s.activate_bkb(lion);
    s.hero(lion).hold();
    let p0 = s.view(lion).pos;
    s.hero(b)
        .face_toward(axe)
        .cast_on(Ab::PRIMAL_ROAR, axe)
        .until_cast();
    s.advance(0.65.s());
    let d = dist_units(s.view(lion).pos, p0);
    assert!((295..=305).contains(&d), "got {d}");
}
