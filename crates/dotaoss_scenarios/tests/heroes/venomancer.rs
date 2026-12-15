//! Protocol-only causal E2E tests for Venomancer (`npc_dota_hero_venomancer`).

use dotaoss_core::rules;
use dotaoss_proto::{DraftedKit, EventKind, ModifierSpec, SlotId};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::VENOMANCER)
}

#[test]
fn venomancer_l1_stats_projected_ult_slot_and_ward_def() {
    let (mut s, [v, foe]) = duel(me(), pudge_at(400));
    let st = s.view(v);
    assert_eq!(
        (st.move_speed, st.max_mana, st.attack_damage_min),
        (Fixed::from_int(280), 303, 46)
    );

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
        dotaoss_core::fixed(dotaoss_core::Dec::of("0.25"))
    );
    assert_eq!(
        (w.collision, w.bound),
        (rules::HERO_COLLISION, rules::HERO_BOUND)
    );
}

#[test]
fn venomous_gale_damage_slow_decay_dot_bkb_talent_cast_range_and_shard_wards() {
    let (mut s, [v, foe]) = duel(
        me().level(10)
            .skills(&[(Ab::VENOMOUS_GALE, 4), (Ab::PLAGUE_WARD, 2)]),
        pudge_at(400),
    );
    let (ms0, foe_pos) = (s.view(foe).move_speed, s.view(foe).pos);
    let impact_dmg = s
        .measure(v, |s| {
            s.hero(v)
                .cast_on(Ab::VENOMOUS_GALE, foe_pos)
                .until_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE);
        })
        .damaged(foe)
        .by(Ab::VENOMOUS_GALE)
        .total();
    assert!(impact_dmg > 0);
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < ms0);

    // 3s periodic DoT ticks AND Gale slow decays linearly over time.
    let dot_dmg = s
        .measure(v, |s| s.advance(7.s()))
        .damaged(foe)
        .by(Ab::VENOMOUS_GALE)
        .total();
    assert!(dot_dmg > 0 && s.view(foe).move_speed > ms_early);
    s.expect_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE);

    // L10R (-5s Gale CD: 18s -> 13s).
    s.hero(v)
        .talent(TalentSlot(1))
        .refresh_hero(true, true)
        .cast_on(Ab::VENOMOUS_GALE, foe_pos)
        .until_cast();
    assert_eq!(
        s.view(v).ability_cooldown_remaining(Ab::VENOMOUS_GALE),
        13.0.s()
    );

    // Cast range: 800 base, 1000 with Shard (tested while rooted at 900u).
    s.hero(v)
        .at(ARENA_WEST)
        .refresh_hero(true, true)
        .control(v, ControlKind::Root, 15.s());
    s.hero(foe).at(arena_east(900));
    let far_pos = s.view(foe).pos;
    let cast_far = s
        .measure(v, |s| {
            s.hero(v).cast_on(Ab::VENOMOUS_GALE, far_pos);
            s.advance(0.6.s());
        })
        .casts()
        .by_seat(v)
        .ability(Ab::VENOMOUS_GALE)
        .any();
    assert!(!cast_far);

    // With Shard: reaches 900u, spawns 2 Plague Wards on hero hit, and damages BKB'd enemy.
    s.hero(v).shard().refresh_hero(true, true);
    s.activate_bkb(foe);
    let is_ward = |u: &dotaoss_proto::UnitView| {
        u.kind == UnitKind::WardCombat && u.summoned_by == Some(Inflictor::Ability(Ab::PLAGUE_WARD))
    };
    let wards0 = s.find_units(v, is_ward).len();
    let bkb_dmg = s
        .measure(v, |s| {
            s.hero(v).cast_on(Ab::VENOMOUS_GALE, far_pos).until_cast();
            s.wait_until(2.s(), "Shard Gale spawns 2 wards", |s| {
                s.find_units(v, is_ward).len() == wards0 + 2
            });
        })
        .damaged(foe)
        .by(Ab::VENOMOUS_GALE)
        .total();
    assert!(bkb_dmg > 0);
}

#[test]
fn snakebite_damage_dot_cast_range_linkens_dispel_and_l20_undispellable() {
    let (mut s, [v, foe]) = duel(me().level(20).learn(Ab::SNAKEBITE, 1), pudge_at(700));
    s.hero(v).control(v, ControlKind::Root, 15.s());
    // Cast range scales 600 (L1) -> 750 (L4): at 700u, L1 cannot cast while rooted; L4 can.
    let cast_l1 = s
        .measure(v, |s| {
            s.hero(v).cast_on(Ab::SNAKEBITE, foe);
            s.advance(0.6.s());
        })
        .casts()
        .by_seat(v)
        .ability(Ab::SNAKEBITE)
        .any();
    assert!(!cast_l1);
    s.hero(v).stop().learn(Ab::SNAKEBITE, 3);

    // Linken's Sphere blocks Snakebite.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    assert_no_ab_dmg(&mut s, v, foe, Ab::SNAKEBITE, |s| {
        s.hero(v).cast_on(Ab::SNAKEBITE, foe).until_cast();
        s.advance(0.5.s());
    });
    s.expect_no_effect(foe, Ef::VENOMANCER_SNAKEBITE);
    let drop_at = s.view(foe).pos;
    s.hero(foe).drop_item(Item::LINKENS_SPHERE, drop_at);

    // Normal cast: instant damage + 0.5s DoT, removable by Basic Dispel.
    s.hero(v).refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::SNAKEBITE, foe)
        .until_effect(foe, Ef::VENOMANCER_SNAKEBITE);
    let instant_dmg = s
        .events_for(v)
        .since(m_hit)
        .damaged(foe)
        .by(Ab::SNAKEBITE)
        .total();
    assert!(instant_dmg > 0);
    s.advance(0.7.s());
    assert!(
        s.events_for(v)
            .since(m_hit)
            .damaged(foe)
            .by(Ab::SNAKEBITE)
            .total()
            > instant_dmg
    );
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::VENOMANCER_SNAKEBITE);

    // L20R (slot 5): Snakebite becomes undispellable even by Strong Dispel.
    s.hero(foe).refresh_hero(false, true);
    s.hero(v)
        .talent(TalentSlot(5))
        .refresh_hero(true, true)
        .cast_on(Ab::SNAKEBITE, foe)
        .until_effect(foe, Ef::VENOMANCER_SNAKEBITE);
    s.dispel(foe, true, false);
    s.expect_effect(foe, Ef::VENOMANCER_SNAKEBITE);
}

#[test]
fn plague_ward_summon_talents_cap_and_poison_sting_innate() {
    let (mut s, [v, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::PLAGUE_WARD, 4)
            .talent(TalentSlot(0)) // L10L +15% regen reduction
            .talent(TalentSlot(2)), // L15L +10% slow
        pudge_at(350).passive(),
    ]);

    // Hero attack applies Poison Sting (-18% slow with L15L).
    let ms0 = s.view(foe).move_speed;
    s.hero(v).attack(foe).until_hit().stop();
    s.expect_effect(foe, Ef::VENOMANCER_POISON_STING);
    assert_eq!(s.view(foe).move_speed, ms0.mul_ratio(82, 100));

    // Break suppresses Poison Sting on hero attack.
    s.dispel(foe, false, false);
    s.break_passives(v, 3.s());
    s.hero(v).attack(foe).until_hit().stop();
    s.expect_no_effect(foe, Ef::VENOMANCER_POISON_STING);

    // L20L (-2s CD -> 3s) and L25L (2.5x ward HP 1125 / dmg 100).
    s.hero(v).talent(TalentSlot(4)).talent(TalentSlot(6));
    let spot = arena_east(150);
    s.hero(v).cast_on(Ab::PLAGUE_WARD, spot).until_cast();
    assert_eq!(
        s.view(v).ability_cooldown_remaining(Ab::PLAGUE_WARD),
        3.0.s()
    );

    let ward = s.wait_summons(v, Ab::PLAGUE_WARD, 1)[0];
    assert_eq!(
        (
            s.unit_view(ward).max_hp,
            s.unit_view(ward).attack_damage_min
        ),
        (1125, 100)
    );
    assert!(s.unit_view(ward).is_debuff_immune());

    // Ward attacks apply VENOMANCER_POISON_STING_WARD on a fresh creep.
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, east(spot, 200));
    s.unit(ward).attack(creep).until_hit();
    s.expect_effect(creep, Ef::VENOMANCER_POISON_STING_WARD);

    // Cap enforcement: spawning many wards via WTF stays bounded at <= 24.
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
fn noxious_plague_dot_spread_scepter_and_lotus_reflection_dedup() {
    let (mut s, [v, foe]) = duel(
        me().level(18).learn(Ab::NOXIOUS_PLAGUE, 3).scepter(),
        pudge_at(400),
    );
    let foe2 = s.spawn_demo_melee_creep(v, Team::Dire, east(s.view(foe).pos, 200));
    let mr0 = s.view(foe).magic_resist;

    let impact = s
        .measure(v, |s| {
            s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, foe).until_cast();
            assert_eq!(
                s.view(v).ability_cooldown_remaining(Ab::NOXIOUS_PLAGUE),
                45.0.s()
            );
            s.wait_effect(foe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
        })
        .damaged(foe)
        .by(Ab::NOXIOUS_PLAGUE)
        .total();
    assert!(impact > 0 && s.view(foe).magic_resist < mr0);
    s.expect_no_effect(foe2, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);

    // Max-HP% DoT ticks every 0.25s, then spreads on 4s expiry with Scepter impact damage.
    let dot = s
        .measure(v, |s| s.advance(1.s()))
        .damaged(foe)
        .by(Ab::NOXIOUS_PLAGUE)
        .total();
    assert!(dot > 0);
    let spread = s
        .measure(v, |s| {
            s.wait_for_effect(foe2, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, 4.5.s());
        })
        .damaged(foe2)
        .by(Ab::NOXIOUS_PLAGUE)
        .total();
    assert!(spread > 0);

    // Lotus reflection keeps L3 4% max-HP/s and recasting deduplicates host.
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.activate_lotus(foe);
    let v_hits = s
        .measure(v, |s| {
            s.hero(v)
                .cast_on(Ab::NOXIOUS_PLAGUE, foe)
                .until_effect(v, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
            s.advance(1.1.s());
        })
        .damaged(v)
        .by(Ab::NOXIOUS_PLAGUE)
        .amounts();
    assert!(v_hits.len() >= 3);

    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, foe).until_cast();
    s.advance(0.6.s());
    let beats = s
        .measure(v, |s| s.advance(1.s()))
        .damaged(foe)
        .by(Ab::NOXIOUS_PLAGUE)
        .amounts();
    assert!(beats.len() <= 5, "beats={}", beats.len());
}

#[test]
fn venomancer_abilities_work_on_drafted_non_venomancer_body() {
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::SNAKEBITE, Ab::VENOMOUS_GALE, Ab::PLAGUE_WARD],
                Ab::NOXIOUS_PLAGUE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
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
fn venomancer_poison_sting_is_lethal_after_stopping_attacks() {
    let (mut s, [veno, axe]) = arena_of([me().level(18).max_abilities(), axe_at(200)]);
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, Ef::VENOMANCER_POISON_STING);
    s.hero(veno).at(arena_east(-1450)).stop();
    s.hero(axe).set_pools(1, 100);
    let extra = (s.view(axe).hp - 2) as u16;
    s.hero(axe).damage(extra, Dk::Pure);
    s.wait_death(axe);
}

#[test]
fn venomancer_plague_ward_prioritizes_enemy_hero_over_closer_lane_creep() {
    let (mut s, [veno, axe]) = arena_of([me().learn(Ab::PLAGUE_WARD, 1), axe_at(450)]);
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
            matches!(e.kind, EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == ward.id())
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

#[test]
fn noxious_plague_slows_the_host_without_slowing_nearby_enemies() {
    let (mut s, [veno, axe, pudge]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(200),
        pudge_at(420),
    ]);
    let (host_ms, peer_ms) = (s.view(axe).move_speed, s.view(pudge).move_speed);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    assert!(s.view(axe).move_speed < host_ms && s.view(pudge).move_speed == peer_ms);
}

#[test]
fn noxious_plague_basic_dispel_triggers_spread_without_ending_the_original_damage() {
    let (mut s, [veno, axe, pudge]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(200).item("item_lotus_orb"),
        pudge_at(420),
    ]);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.measure(axe, |s| {
        s.hero(axe).use_item_on("item_lotus_orb", axe);
        s.advance(1.3.s());
    })
    .damaged(axe)
    .by(Ab::NOXIOUS_PLAGUE)
    .assert_any();
    s.expect_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);
}

#[test]
fn noxious_plague_spreads_the_casters_snakebite_on_natural_expiration() {
    let (mut s, [veno, axe, pudge]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(200).level(18),
        pudge_at(420).level(18),
    ]);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .cast_on(Ab::SNAKEBITE, axe)
        .until_cast();
    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, 5.5.s());
    s.events_for(axe)
        .damaged(axe)
        .by(Ab::SNAKEBITE)
        .assert_any();
    s.advance(1.2.s());
    s.events_for(pudge)
        .damaged(pudge)
        .by(Ab::SNAKEBITE)
        .assert_any();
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
    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, 6.s());
    let dur = |seat: SeatHandle| {
        s.view(seat)
            .effect_duration(Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
            .unwrap()
    };
    assert_eq!(dur(sk), dur(pudge));
}

#[test]
fn plague_ward_poison_sting_stacks_with_venomancers_poison_sting() {
    let (mut s, [veno, axe]) = arena_of([me().level(18).max_abilities().refresh(), axe_at(200)]);
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, Ef::VENOMANCER_POISON_STING);
    s.hero(veno).cast_on(Ab::PLAGUE_WARD, arena_east(360));
    s.wait_for_effect(axe, Ef::VENOMANCER_POISON_STING_WARD, 2.s());
    s.expect_effect(axe, Ef::VENOMANCER_POISON_STING);
}

#[test]
fn noxious_plague_deals_its_first_health_based_tick_at_impact() {
    let (mut s, [veno, axe]) = arena_of([
        me().level(18).max_abilities().refresh(),
        axe_at(200).level(18),
    ]);
    let log = s.measure(veno, |s| {
        s.hero(veno)
            .cast_on(Ab::NOXIOUS_PLAGUE, axe)
            .until_damage_on(axe);
    });
    let q = log.damaged(axe).by(Ab::NOXIOUS_PLAGUE);
    let first_t = q.first_time().expect("impact time");
    assert_eq!(q.times().into_iter().filter(|&t| t == first_t).count(), 2);
}

#[test]
fn venomancer_snakebite_deals_damage_when_debuffed_target_attacks() {
    let (mut s, [veno, axe]) = arena_of([me().level(7).learn(Ab::SNAKEBITE, 4), axe_at(250)]);
    s.hero(veno)
        .cast_on(Ab::SNAKEBITE, axe)
        .until_effect(axe, Ef::VENOMANCER_SNAKEBITE);
    let vpos = s.view(veno).pos;
    s.hero(axe).at(east(vpos, 80));
    s.hero(veno).stun(veno, 2.s());
    let hp0 = s.view(axe).hp;
    let max_hit = s
        .measure(axe, |s| {
            s.hero(axe).attack(veno).until_hit().stop();
            s.advance(70.ms());
        })
        .damaged(axe)
        .by(Ab::SNAKEBITE)
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(max_hit >= 80 && hp0 - s.view(axe).hp >= 80);
}

#[test]
fn venomancer_noxious_plague_initial_impact_is_non_lethal() {
    let (mut s, [veno, axe]) = arena_of([me().level(6).learn(Ab::NOXIOUS_PLAGUE, 1), axe_at(250)]);
    s.hero(axe).set_pools(1, 100);
    s.hero(veno).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_hit();
    assert!(s.is_alive(axe));
}

#[test]
fn venomancer_noxious_plague_spread_copies_venomous_gale_and_poison_sting() {
    let (mut s, [veno, axe, sven]) = arena_of([
        me().level(6)
            .skills(&[(Ab::VENOMOUS_GALE, 1), (Ab::NOXIOUS_PLAGUE, 1)]),
        axe_at(160).item("item_heart"),
        Seat::dire(Hero::SVEN)
            .at(arena_offset(160, 420))
            .item("item_heart"),
    ]);
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, Ef::VENOMANCER_POISON_STING);
    s.hero(veno)
        .stop()
        .cast_on(Ab::VENOMOUS_GALE, arena_east(600))
        .until_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS);
    s.expect_no_effect(sven, Ef::VENOMANCER_VENOMOUS_GALE);
    s.expect_no_effect(sven, Ef::VENOMANCER_POISON_STING);
    s.wait_for_effect(sven, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 5.s());
    s.expect_effect(sven, Ef::VENOMANCER_VENOMOUS_GALE);
    s.expect_effect(sven, Ef::VENOMANCER_POISON_STING);
}

#[test]
fn venomancer_noxious_plague_reinfection_preserves_remaining_duration() {
    let (mut s, [veno, axe]) = arena_of([
        me().level(6).learn(Ab::NOXIOUS_PLAGUE, 1),
        axe_at(250).item("item_heart"),
    ]);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.advance(2.5.s());
    let before = s
        .view(axe)
        .effect_remaining(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .unwrap();
    assert!(before < 2.s());
    s.hero(veno)
        .refresh()
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_cast();
    s.advance(0.6.s());
    let after = s
        .view(axe)
        .effect_remaining(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .unwrap_or(0.s());
    assert!(after <= before.saturating_sub(0.5.s()));
}

#[test]
fn venomancer_poison_sting_does_not_break_blink_dagger_or_healing_salve() {
    let (mut s, [veno, axe]) = arena_of([
        me(),
        axe_at(250).item(Item::BLINK_DAGGER).item("item_flask"),
    ]);
    s.hero(veno)
        .attack(axe)
        .until_effect(axe, Ef::VENOMANCER_POISON_STING);
    s.hero(veno).stop();
    s.advance(3.1.s());
    let hp_ref = s.view(axe).hp;
    s.wait_until(1.2.s(), "one Poison Sting tick fires", |s| {
        s.view(axe).hp < hp_ref
    });
    s.expect_effect(axe, Ef::VENOMANCER_POISON_STING);
    s.hero(axe)
        .set_pools(50, 100)
        .use_item_on("item_flask", axe)
        .until_effect(axe, Ef::MENDING);
    s.advance(1.3.s());
    assert_eq!(s.view(axe).item_cooldown(Item::BLINK_DAGGER), 0.s());
    assert_eq!(s.view(axe).item_mute(Item::BLINK_DAGGER), 0.s());
    s.expect_effect(axe, Ef::MENDING);
}

/// S10-19: Allied hero under Venomous Gale below 25% HP is deniable via ally `Order::Attack`.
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
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).learn(Ab::PLAGUE_WARD, 1),
        Seat::dire(HeroId::AXE).east(450).passive(),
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

/// Known Dota 7.42a bug: Venomancer Noxious Plague initial impact kills low-HP heroes in Dota 7.42a.
/// `DotaOSS` enforces the intended Patch 7.41 rule: Noxious Plague initial impact is non-lethal.
#[test]
fn dota_bug_venomancer_noxious_plague_initial_non_lethal() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(6)
            .learn(Ab::NOXIOUS_PLAGUE, 1),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-noxious-plague-non-lethal",
        "Venomancer Noxious Plague initial impact is non-lethal (Dota 7.42a kills 1-HP hero)",
    )
    .build();
    s.hero(axe).set_pools(1, 100);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_hit_on(axe);
    s.observe(axe)
        .alive
        .expect_dota_bug(
            "dota-742a-noxious-plague-non-lethal",
            "Venomancer Noxious Plague initial impact is non-lethal (Dota 7.42a kills 1-HP hero)",
        )
        .assert_true();
}
