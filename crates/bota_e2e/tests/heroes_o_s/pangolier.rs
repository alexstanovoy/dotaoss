//! Pangolier (`npc_dota_hero_pangolier`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, ModifierSpec, StatusFlags,
};
use bota_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, assert_duration_approx};

use super::{arena, dmg_by, fx, passive_arena, pt};

fn pango() -> Seat {
    Seat::rad(HeroId::PANGOLIER)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn pangolier_spawn_stats_slots_and_fortune_favors_the_bold_innate() {
    let (mut s, [pango, foe]) = arena([pango(), pudge(500)]);
    let st = s.view(pango);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed,
        ),
        (fx(20), fx(17), fx(16), fx(300))
    );
    // Roll Up is Shard-only and hidden from bar until Shard is acquired.
    assert_eq!(
        st.ability_bar(),
        vec![
            Ab::SWASHBUCKLE,
            Ab::SHIELD_CRASH,
            Ab::LUCKY_SHOT,
            Ab::GYROSHELL
        ]
    );

    s.wait_effect(foe, Ef::FORTUNE_FAVORS_THE_BOLD);
    s.apply_pure_break(pango);
    s.wait_effect_end(foe, Ef::FORTUNE_FAVORS_THE_BOLD);
}

#[test]
fn pangolier_swashbuckle_lands_at_anchor_and_slashes_perpendicular_to_dash() {
    let (mut s, [pango, foe]) = arena([
        pango()
            .level(12)
            .skills(&[(Ab::SWASHBUCKLE, 4), (Ab::LUCKY_SHOT, 4)]),
        Seat::dire(HeroId::PUDGE).offset(220, 380).no_auto_attack(),
    ]);
    let (anchor, foe_pos, hp0) = (arena_east(220), s.view(foe).pos, s.view(foe).hp);
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, anchor, foe_pos)
        .until_cast();
    s.wait_within(pango, anchor, 30);
    s.wait_effect(foe, Ef::SWASHBUCKLE_SLOW);
    s.advance(0.5.s());
    assert!(hp0 - s.view(foe).hp > 100);
}

#[test]
fn pangolier_lucky_shot_procs_on_attacks_and_ability_damage_and_respects_break_and_bkb() {
    let (mut s, [pango, foe]) = TestServer::arena([
        pango()
            .level(10)
            .skills(&[(Ab::SHIELD_CRASH, 1), (Ab::LUCKY_SHOT, 4)]),
        pudge(150)
            .level(15)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ])
    .immortal_heroes(true)
    .build();
    let base_armor = s.view(foe).armor;

    // Auto-attacks proc Lucky Shot (-8 armor, -140 AS floored at 20).
    for _ in 0..25 {
        s.hero(pango).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::LUCKY_SHOT) {
            break;
        }
    }
    s.expect_effect(foe, Ef::LUCKY_SHOT);
    assert_eq!(base_armor - s.view(foe).armor, fx(8));
    assert_eq!(s.view(foe).attack_speed, 20);

    // L10R raises armor reduction to 10; Shield Crash ability damage procs it.
    s.hero(pango)
        .talent("special_bonus_unique_pangolier_luckyshot_armor");
    s.wait_effect_end(foe, Ef::LUCKY_SHOT);
    for _ in 0..25 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_damage_on(foe);
        if s.view(foe).has_effect(Ef::LUCKY_SHOT) {
            break;
        }
    }
    assert_eq!(base_armor - s.view(foe).armor, fx(10));

    // BKB on enemy and Break on Pangolier both prevent Lucky Shot procs.
    s.wait_effect_end(foe, Ef::LUCKY_SHOT);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    for _ in 0..10 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_damage_on(foe);
    }
    s.expect_no_effect(foe, Ef::LUCKY_SHOT);

    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.apply_pure_break(pango);
    for _ in 0..6 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_damage_on(foe);
    }
    s.expect_no_effect(foe, Ef::LUCKY_SHOT);
}

#[test]
fn pangolier_shield_crash_hop_damage_barrier_and_scepter_slashes() {
    let run = |scepter: bool| {
        let mut spec = pango()
            .level(12)
            .skills(&[(Ab::SWASHBUCKLE, 4), (Ab::SHIELD_CRASH, 4)]);
        if scepter {
            spec = spec.scepter();
        }
        let (mut s, [pango, foe]) =
            TestServer::arena([spec, pudge(250).level(15).no_auto_attack()])
                .facing_each_other()
                .build();
        let (start, hp0) = (s.view(pango).pos, s.view(foe).hp);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
        if scepter {
            s.advance(0.6.s());
        }
        assert!(s.view(pango).pos != start && s.view(pango).barrier_total() > 0);
        hp0 - s.view(foe).hp
    };
    let (base_dmg, scep_dmg) = (run(false), run(true));
    assert!(base_dmg > 0 && scep_dmg > base_dmg);
}

#[test]
fn pangolier_rolling_thunder_dispel_stun_rollup_pause_mr_and_stop() {
    let (mut s, [pango, foe]) = TestServer::arena([
        pango().level(18).max_abilities().shard(),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(250)
            .level(15)
            .learn(Ab::VOID, 4)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    assert_eq!(s.view(pango).ability_level(Ab::ROLLUP), Some(1));

    s.hero(foe).cast_on(Ab::VOID, pango).until_cast();
    s.wait_status_end(pango, StatusFlags::STUNNED);
    s.expect_effect(pango, Ef::NIGHT_STALKER_VOID);

    let foe_hp0 = s.view(foe).hp;
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.expect_status(pango, StatusFlags::DEBUFF_IMMUNE);
    s.expect_no_effect(pango, Ef::NIGHT_STALKER_VOID);
    let mr_roll = s.view(pango).magic_resist_bp();

    s.wait_effect(foe, Ef::GYROSHELL_STUNNED);
    assert!(s.view(foe).hp < foe_hp0);

    // Roll Up pauses Gyroshell duration & does not stack magic resist.
    let rem_before = s.view(pango).effect_remaining(Ef::GYROSHELL).unwrap();
    s.hero(pango).cast(Ab::ROLLUP).until_cast();
    s.expect_effect(pango, Ef::ROLLUP);
    assert_eq!(s.view(pango).magic_resist_bp(), mr_roll);
    s.advance(1.s());

    s.wait_until(0.5.s(), "ROLLUP_STOP available", |s| {
        s.view(pango).try_ability(Ab::ROLLUP_STOP).is_some()
    });
    s.hero(pango).cast(Ab::ROLLUP_STOP).until_cast();
    s.expect_no_effect(pango, Ef::ROLLUP);
    let rem_resumed = s.view(pango).effect_remaining(Ef::GYROSHELL).unwrap();
    assert!(rem_resumed + 250.ms() >= rem_before);

    s.wait_until(0.5.s(), "GYROSHELL_STOP available", |s| {
        s.view(pango).try_ability(Ab::GYROSHELL_STOP).is_some()
    });
    s.hero(pango).cast(Ab::GYROSHELL_STOP).until_cast();
    s.expect_no_effect(pango, Ef::GYROSHELL);
    s.expect_cooldown(pango, Ab::GYROSHELL);
}

#[test]
fn pangolier_rolling_thunder_damage_scales_with_attack_damage() {
    let gyro_collision = |rapier: bool| {
        let mut spec = pango().level(6).learn(Ab::GYROSHELL, 1);
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s, [pango, foe]) =
            TestServer::arena([spec, pudge(120).level(15).no_auto_attack()])
                .facing_each_other()
                .build();
        s.hero(pango)
            .cast(Ab::GYROSHELL)
            .until_hit_on(foe)
            .damaged(foe)
            .by(Ab::GYROSHELL)
            .total()
    };
    assert!(gyro_collision(true) > gyro_collision(false) + 150);
}

#[test]
fn pangolier_unlearned_reactive_rollup_rolls_away_and_stuns_without_damage() {
    let mid_open = pt(9000, 9000);
    let (mut s, [pango, foe]) = arena([
        pango().at(mid_open).shard(),
        Seat::dire(HeroId::PUDGE).at(mid_open + pt(110, 0)),
    ]);
    let start_x = s.view(pango).pos.x;
    s.hero(pango).cast(Ab::ROLLUP).until_cast();
    s.measure(pango, |s| {
        s.hero(foe).attack(pango).until_hit();
        s.wait_effect(foe, Ef::GYROSHELL_STUNNED);
        s.advance(150.ms());
    })
    .damaged(foe)
    .assert_none();
    assert!(s.view(pango).pos.x < start_x, "Roll Up rolls away");
}

#[test]
fn pangolier_reactive_rollup_damage_independent_of_attack_damage() {
    let reactive_dmg = |rapier: bool| {
        let mut spec = pango().level(6).learn(Ab::GYROSHELL, 1).shard();
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s, [pango, foe]) = arena([spec, pudge(120).level(15)]);
        s.hero(pango).cast(Ab::ROLLUP).until_cast();
        dmg_by(&mut s, pango, foe, Ab::ROLLUP, |s| {
            s.hero(foe).attack(pango).until_hit();
            s.wait_for_damage_on(pango, foe, 1.5.s());
        })
    };
    assert_eq!(reactive_dmg(true), reactive_dmg(false));
}

#[test]
fn pangolier_swashbuckle_cancels_rolling_thunder_with_item_potency() {
    let (mut s, [pango, foe]) = arena([
        pango()
            .level(6)
            .skills(&[(Ab::SWASHBUCKLE, 1), (Ab::GYROSHELL, 1)])
            .item(ItemId::DESOLATOR),
        pudge(300),
    ]);
    let armor0 = s.view(foe).armor;
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.expect_effect(pango, Ef::GYROSHELL);
    let (at, foe_pos) = (s.view(pango).pos, s.view(foe).pos);
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, at, foe_pos)
        .until_cast();
    s.expect_no_effect(pango, Ef::GYROSHELL);
    s.wait_until(1.s(), "Swashbuckle applies Desolator corruption", |s| {
        s.view(foe).armor < armor0
    });
    // Desolator (-6 armor) at 60% item potency = -3.6 armor.
    let armor_loss = armor0 - s.view(foe).armor;
    assert!(armor_loss > fx(3) && armor_loss < Fixed::from_ratio(45, 10));
}

#[test]
fn pangolier_octarine_cdr_reduces_swashbuckle_shield_crash_and_gyroshell() {
    let (mut s, [pango, _]) = arena([
        pango()
            .level(18)
            .skills(&[
                (Ab::SWASHBUCKLE, 4),
                (Ab::SHIELD_CRASH, 4),
                (Ab::GYROSHELL, 3),
            ])
            .item(ItemId::OCTARINE_CORE),
        pudge(2000),
    ]);
    let away = arena_east(300);
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, away, away + pt(200, 0))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(pango).ability_cooldown_remaining(Ab::SWASHBUCKLE),
        8.s(),
        0.ms(),
        "Octarine Swashbuckle CD",
    );
    s.advance(1.s());
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(pango).ability_cooldown_remaining(Ab::SHIELD_CRASH),
        4.8.s(),
        0.ms(),
        "Octarine Shield Crash CD",
    );
    s.advance(1.s());
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    let started = s.game_time();
    s.wait_until(0.5.s(), "GYROSHELL_STOP available", |s| {
        s.view(pango).try_ability(Ab::GYROSHELL_STOP).is_some()
    });
    s.hero(pango).cast(Ab::GYROSHELL_STOP).until_cast();
    // The original slot returns after Stop. Include the time spent in Gyroshell.
    let left = s.view(pango).ability_cooldown_remaining(Ab::GYROSHELL);
    assert_eq!(
        bota_e2e::frames(left) + bota_e2e::frames(s.game_time() - started),
        80 * 30 * 80 / 100
    );
}

#[test]
fn pangolier_rollup_movement_combo_and_hostile_root() {
    let (mut s, [pango, foe]) = arena([
        pango()
            .level(18)
            .skills(&[(Ab::SHIELD_CRASH, 4), (Ab::GYROSHELL, 3)])
            .shard(),
        pudge(2000),
    ]);
    s.hero(pango).cast(Ab::ROLLUP).until_cast();
    let locked_pos = s.view(pango).pos;
    let _ = s.hero(pango).try_move_to(locked_pos + pt(400, 0));
    s.advance(400.ms());
    assert_eq!(s.view(pango).pos, locked_pos, "Roll Up is immobile");

    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(0.6.s());
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.wait_until(0.5.s(), "GYROSHELL_STOP available", |s| {
        s.view(pango).try_ability(Ab::GYROSHELL_STOP).is_some()
    });
    s.hero(pango).cast(Ab::GYROSHELL_STOP).until_cast();
    s.wait_effect_end(pango, Ef::ROLLUP);
    s.hero(pango).refresh();
    s.hero(foe).control(pango, ControlKind::Root, 3.s());
    s.hero(pango).try_cast(Ab::GYROSHELL).expect_any_rejected();
}

#[test]
fn pangolier_fortune_reduces_brewmaster_fire_stance_crit_proc_chance() {
    let crits = |defender: HeroId| -> usize {
        let (mut s, [brew, foe]) = TestServer::arena([
            Seat::rad(HeroId::BREWMASTER).level(8).max_abilities(),
            Seat::dire(defender).east(170),
        ])
        .wtf(true)
        .seed(3)
        .master_key([3; 32])
        .build();
        s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
        let storm_as = s.view(brew).attack_speed;
        s.hero(brew).cast(Ab::DRUNKEN_BRAWLER).until_cast();
        assert!(s.view(brew).attack_speed > storm_as);
        s.hero(brew).apply_modifier(
            brew,
            ModifierSpec {
                physical_damage: 2500,
                attack_speed: 600,
                ..ModifierSpec::NOMINAL
            },
            40.s(),
        );
        s.hero(foe)
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                40.s(),
            )
            .set_pools(100, 100);
        let mark = s.checkpoint();
        let _ = s.hero(brew).attack(foe);
        s.wait_until(30.s(), "60 Brewmaster attacks land", |s| {
            s.events_for(brew)
                .since(mark)
                .damaged(foe)
                .by_source_seat(brew)
                .by_attack()
                .count()
                >= 60
        });
        s.events_for(brew)
            .since(mark)
            .damaged(foe)
            .by_source_seat(brew)
            .by_attack()
            .iter()
            .take(60)
            .filter(|e| {
                matches!(
                    e.kind,
                    bota_proto::EventKind::Damaged { critical: true, .. }
                )
            })
            .count()
    };
    let (ordinary, pango) = (crits(HeroId::AXE), crits(HeroId::PANGOLIER));
    assert!(pango < ordinary, "Axe={ordinary}/60, Pangolier={pango}/60");
}

/// S09-16: Pangolier Shield Crash barrier is a flat 240 at rank 4 regardless of hero count hit.
#[test]
fn pangolier_shield_crash_barrier_does_not_multiply_by_heroes_hit() {
    let (mut s, [pango, _, _]) = passive_arena([
        pango()
            .level(7)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(400)),
        Seat::dire(HeroId::AXE).east(225),
        Seat::dire(HeroId::LION).offset(225, 60),
    ]);
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    let barrier = s
        .view(pango)
        .barriers
        .iter()
        .find(|b| b.effect == Some(Ef::SHIELD_CRASH_BUFF))
        .expect("Shield Crash barrier present")
        .maximum;
    assert_eq!(barrier, 240);
}

/// S09-17: Pangolier is disarmed while Rolling Thunder (Gyroshell) is active.
#[test]
fn pangolier_rolling_thunder_disarms_caster() {
    let (mut s, [pango, _]) = arena([
        pango().level(6).learn(Ab::GYROSHELL, 1).held(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ]);
    s.hero(pango)
        .cast(Ab::GYROSHELL)
        .until_effect(pango, Ef::GYROSHELL);
    s.expect_status(pango, StatusFlags::DISARMED);
}
