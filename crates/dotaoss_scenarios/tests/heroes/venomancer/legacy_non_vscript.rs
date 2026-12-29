//! Genuinely non-VScript-replayable legacy scenarios for Venomancer
//! (`ability_bar()`/`PLAGUE_WARD_UNIT`, `s.wtf(true)` ward cap, Ability Draft,
//! `EventKind::AttackLaunched` deny check, `ModifierSpec` status resist,
//! and `start_game`/`create_creeps` Plague Ward hero-priority test).

use dotaoss_core::rules;
use dotaoss_proto::{DraftedKit, EventKind, ModifierSpec, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::VENOMANCER)
}

#[test]
fn venomancer_projected_ult_slot_and_ward_def() {
    let (mut s, [v, foe]) = duel(me(), pudge_at(400));
    s.hero(v).level(6).skills(&[
        (Ab::VENOMOUS_GALE, 1),
        (Ab::SNAKEBITE, 1),
        (Ab::PLAGUE_WARD, 1),
        (Ab::NOXIOUS_PLAGUE, 1),
    ]);
    assert_eq!(
        s.view(v)
            .ability_bar()
            .iter()
            .position(|&id| id == Ab::NOXIOUS_PLAGUE),
        Some(3)
    );
    s.hero(v)
        .cast_on(Ab::NOXIOUS_PLAGUE, foe)
        .until_effect(foe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);

    let w = dotaoss_core::heroes::venomancer::PLAGUE_WARD_UNIT;
    assert_eq!((w.attack_time, w.day_vision), (1400, 800));
    assert_eq!(
        w.hp_regen,
        dotaoss_core::Dec(250).per_second().per_tick().fixed()
    );
    assert_eq!(
        (w.collision, w.bound),
        (rules::HERO_COLLISION, rules::HERO_BOUND)
    );
}

#[test]
fn plague_ward_l25l_stats_debuff_immune_and_wtf_cap() {
    let (mut s, [v, _foe]) = arena_facing([
        me().level(25)
            .learn(Ab::PLAGUE_WARD, 4)
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>()),
        pudge_at(350).passive(),
    ]);
    let spot = arena_east(150);
    s.hero(v).cast_on(Ab::PLAGUE_WARD, spot).until_cast();
    let ward = s.wait_summons(v, Ab::PLAGUE_WARD, 1)[0];
    assert_eq!(
        (
            s.unit_view(ward).max_hp,
            s.unit_view(ward).attack_damage_min
        ),
        (1125, 100)
    );
    assert!(s.unit_view(ward).is_debuff_immune());

    s.wtf(true);
    for i in 0..28 {
        s.hero(v)
            .cast_on(
                Ab::PLAGUE_WARD,
                spot + dotaoss_proto::Vec2::from_ints(i * 10, 80),
            )
            .until_cast();
    }
    let ward_count = s
        .find_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(Ab::PLAGUE_WARD))
        })
        .len();
    assert!(ward_count <= 24, "wards={ward_count}");
}

#[test]
fn venomancer_abilities_work_on_drafted_non_venomancer_body() {
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [Ab::SNAKEBITE, Ab::VENOMOUS_GALE, Ab::PLAGUE_WARD],
                Ab::NOXIOUS_PLAGUE,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            Seat::rad(Hero::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SNAKEBITE, 2),
            pudge_at(350),
        ])
        .build();
    let dmg = s
        .measure(sven, |s| {
            s.hero(sven)
                .cast_on(Ab::SNAKEBITE, foe)
                .until_effect(foe, Ef::VENOMANCER_SNAKEBITE);
        })
        .damaged(foe)
        .by(Ab::SNAKEBITE)
        .total();
    assert!(dmg > 0);
}

#[test]
fn spread_noxious_plague_has_fixed_duration_through_status_resistance() {
    let (mut s, [veno, axe, pudge, sk]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(200).level(18),
        pudge_at(430).level(18),
        dire(Hero::SAND_KING, 630).level(18),
    ]);
    s.hero(sk).apply_modifier(
        sk,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    assert!(s.view(sk).status_resist > s.view(pudge).status_resist);
    s.hero(veno).cast_on(Ab::NOXIOUS_PLAGUE, axe);
    // It flies to each of them, and reaches Sand King, twice as far off, later.
    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, 6.s());
    s.wait_for_effect(sk, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, 1.s());
    let dur = |seat: SeatHandle| {
        s.view(seat)
            .effect_duration(Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
            .unwrap()
    };
    assert_eq!(dur(sk), dur(pudge));
}

#[test]
fn allied_hero_under_venomous_gale_below_quarter_hp_is_deniable() {
    let (mut s, [veno, axe, lion]) = arena_of([
        me().learn(Ab::VENOMOUS_GALE, 1).passive(),
        axe_at(300).passive(),
        dire(Hero::LION, 420),
    ]);
    s.hero(lion).hold();
    let axe_pos = s.view(axe).pos;
    s.hero(veno)
        .face_toward(axe_pos)
        .cast_on(Ab::VENOMOUS_GALE, axe_pos)
        .until_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE);

    s.hero(axe).set_pools(10, 100);
    let mark = s.checkpoint();
    s.hero(lion).attack(axe);
    let (axe_for_lion, lion_self) = (s.entity_of(lion, axe).unwrap(), s.view(lion).id);
    s.wait_until(1.5.s(), "Lion swings to deny Venomous-Galed Axe", |s| {
        s.events_for(lion).since(mark).raw().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::AttackLaunched { attacker, target }
                    if attacker == lion_self && target == Some(axe_for_lion)
            )
        })
    });
}

/// Known Dota 7.42a bug: newly spawned Venomancer Plague Ward fails to prioritize an enemy hero
/// over a closer lane creep in Dota 7.42a. `DotaOSS` enforces the intended hero-priority rule.
#[test]
fn dota_bug_venomancer_plague_ward_prioritizes_hero() {
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(Hero::VENOMANCER).learn(Ab::PLAGUE_WARD, 1),
        Seat::dire(Hero::AXE).east(450).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-plague-ward-hero-priority",
        "Newly spawned Venomancer Plague Ward prioritizes nearest enemy hero over closer lane creep",
    )
    .build();
    s.start_game();
    s.create_creeps(veno, true, arena_east(140));
    let hero_id = s.seen_hero(veno, axe).id;
    let mv = s.checkpoint();
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, ARENA_WEST)
        .until_cast();
    let ward = s.wait_spawn(veno, "Plague Ward", |u| {
        u.effects.iter().any(|e| e.id == Ef::VENOMANCER_PLAGUE_WARD)
    });
    s.wait_until(1.2.s(), "Plague Ward lands first attack", |s| {
        s.events_for(veno).since(mv).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    source: Some(src),
                    inflictor: None,
                    ..
                } if src == ward.id()
            )
        })
    });
    let first_victim = s
        .events_for(veno)
        .since(mv)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == ward.id() => Some(target),
            _ => None,
        })
        .expect("ward attack");
    assert_eq!(first_victim, hero_id);
}
