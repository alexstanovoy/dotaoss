//! Primal Beast (`npc_dota_hero_primal_beast`) black-box causal E2E tests.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, dist_units,
};

use dotaoss_scenarios::helpers::{arena, assert_dmg_by, assert_no_dmg_by, fx, pt};

fn pb() -> Seat {
    Seat::rad(HeroId::PRIMAL_BEAST)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn colossal_innate_grants_slow_resist_and_persists_under_break() {
    let (mut s, [pb, foe]) = arena([
        pb().level(15),
        Seat::dire(HeroId::VENOMANCER)
            .east(300)
            .level(7)
            .learn(Ab::VENOMOUS_GALE, 4)
            .no_auto_attack(),
    ]);
    s.wait_effect(pb, Ef::COLOSSAL);
    let base_ms = s.view(pb).move_speed;
    s.hero(foe)
        .cast_on(Ab::VENOMOUS_GALE, ARENA_WEST)
        .until_hit();
    assert!(s.view(pb).move_speed > base_ms * Fixed::from_ratio(55, 100));
    s.apply_pure_break(pb);
    s.advance(0.2.s());
    s.expect_status(pb, StatusFlags::BROKEN);
    s.expect_effect(pb, Ef::COLOSSAL);
}

#[test]
fn onslaught_windup_release_rush_and_trample_combo() {
    let (mut s, [pb, foe]) = arena([
        pb().level(15)
            .skills(&[(Ab::ONSLAUGHT, 4), (Ab::TRAMPLE, 4)]),
        pudge(450).level(15).no_auto_attack(),
    ]);
    let (start_x, hp0) = (s.view(pb).pos.x, s.view(foe).hp);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(950))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.expect_effect(pb, Ef::TRAMPLE);
    s.advance(0.8.s());
    s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
    s.wait_status(foe, StatusFlags::STUNNED);
    s.advance(0.3.s());
    assert!(s.view(pb).pos.x > start_x + fx(400) && hp0 - s.view(foe).hp > 150);
}

#[test]
fn onslaught_knocks_ally_back_without_damage_or_stun() {
    let (mut s, [pb, ally, _]) = arena([
        pb().level(15).learn(Ab::ONSLAUGHT, 4),
        Seat::rad(HeroId::AXE).east(250).level(15),
        pudge(1500),
    ]);
    let ally_pos0 = s.view(ally).pos;
    s.measure(pb, |s| {
        s.hero(pb)
            .cast_on(Ab::ONSLAUGHT, ally_pos0 + pt(500, 0))
            .until_cast();
        s.advance(1.s());
        s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
        s.wait_forced_move(ally);
        s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);
    })
    .damaged(ally)
    .assert_none();
    assert!(s.view(ally).pos.x > ally_pos0.x + fx(80));
    s.expect_no_status(ally, StatusFlags::STUNNED);
}

#[test]
fn onslaught_does_not_displace_bkb_enemy() {
    let (mut s, [pb, foe]) = arena([
        pb().level(15).learn(Ab::ONSLAUGHT, 4),
        pudge(450)
            .level(15)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let foe_pos0 = s.view(foe).pos;
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, foe_pos0 + pt(500, 0))
        .until_cast();
    s.advance(1.s());
    s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE).until_cast();
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);
    assert_eq!(s.view(foe).pos, foe_pos0);
}

#[test]
fn trample_hits_bkb_mr_talent_ignores_blink_jump_and_respects_break() {
    let (mut s, [pb, foe]) = arena([
        pb().level(25)
            .learn(Ab::TRAMPLE, 4)
            .talent("special_bonus_unique_primal_beast_trample_magic_resist")
            .talent("special_bonus_unique_primal_beast_colossal_trample")
            .item(ItemId::BLINK_DAGGER),
        pudge(120)
            .level(15)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();

    // L10L +25% MR during Trample combines multiplicatively with base MR.
    let mr0 = s.view(pb).magic_resist_bp();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    assert_eq!(
        s.view(pb).magic_resist_bp(),
        10000 - (10000 - mr0) * 75 / 100
    );

    // Walking deals Magical step damage through BKB.
    assert_dmg_by(&mut s, pb, foe, Ab::TRAMPLE, |s| {
        let _ = s.hero(pb).move_to(arena_east(420));
        s.wait_for_damage_on(pb, foe, 1.5.s());
    });

    // Blink Dagger >400u instant teleport jump does NOT trigger burst Trample stomps.
    s.hero(pb)
        .at(ARENA_WEST)
        .refresh()
        .cast(Ab::TRAMPLE)
        .until_cast();
    assert_no_dmg_by(&mut s, pb, foe, Ab::TRAMPLE, |s| {
        s.hero(pb)
            .use_item_on(ItemId::BLINK_DAGGER, arena_east(1000))
            .until_cast();
        s.advance(100.ms());
    });

    // Break suppresses Trample stomps while walking.
    s.hero(pb)
        .at(arena_east(120))
        .refresh()
        .cast(Ab::TRAMPLE)
        .until_cast();
    s.apply_pure_break(pb);
    assert_no_dmg_by(&mut s, pb, foe, Ab::TRAMPLE, |s| {
        let _ = s.hero(pb).move_to(arena_east(420));
        s.advance(0.8.s());
    });
}

#[test]
fn uproar_stacks_roar_buffs_l20_dispel_scepter_bkb_and_damage_sources() {
    let (mut s, [pb, ally, foe]) = arena([
        pb().level(20)
            .learn(Ab::UPROAR, 4)
            .talent("special_bonus_unique_primal_beast_uproar_armor")
            .talent("special_bonus_unique_primal_beast_roar_dispells")
            .scepter()
            .no_auto_attack(),
        Seat::rad(HeroId::ORACLE)
            .east(-200)
            .level(7)
            .learn(Ab::PURIFYING_FLAMES, 4),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(250)
            .level(15)
            .learn(Ab::VOID, 4)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);

    // Allied hero spell damage + enemy hits build 3 Uproar stacks.
    s.hero(ally).cast_on(Ab::PURIFYING_FLAMES, pb).until_cast();
    for _ in 0..2 {
        s.hero(foe)
            .refresh_hero(true, true)
            .cast_on(Ab::VOID, pb)
            .until_cast();
        s.wait_status_end(pb, StatusFlags::STUNNED);
    }
    assert_eq!(s.view(pb).effect_stacks(Ef::UPROAR_STACKS), Some(3));
    s.expect_effect(pb, Ef::NIGHT_STALKER_VOID);

    // Uproar: +40 dmg/stack, +11 armor/stack, L20 Basic Dispel, Scepter waves hit BKB (no Break).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let (dmg0, arm0) = (s.view(pb).attack_damage, s.view(pb).armor);
    assert_dmg_by(&mut s, pb, foe, Ab::UPROAR, |s| {
        s.hero(pb).cast(Ab::UPROAR).until_cast();
        s.wait_for_damage_on(pb, foe, 1.5.s());
    });
    s.expect_effect(pb, Ef::UPROAR_ROAR);
    assert_eq!(s.view(pb).attack_damage - dmg0, 3 * 40);
    assert_eq!(s.view(pb).armor - arm0, fx(3 * 11));
    s.expect_no_effect(pb, Ef::NIGHT_STALKER_VOID);
    s.expect_no_status(foe, StatusFlags::BROKEN);
}

#[test]
fn rock_throw_shard_min_range_damage_stun_and_pulverize_bkb_lotus_reset() {
    let (mut s, [pb, foe]) = arena([
        pb().level(25)
            .learn(Ab::PULVERIZE, 3)
            .talent("special_bonus_unique_primal_beast_pulverize_duration")
            .shard(),
        pudge(700)
            .level(15)
            .item("item_black_king_bar")
            .item(ItemId::LOTUS_ORB)
            .no_auto_attack(),
    ]);

    // Dota 7.42a build 6997: Shard Rock Throw clamps < 550u aim points outward to 550u min range,
    // which lands within 225u impact radius of a target at 700u for Physical damage + stun.
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(300))
        .until_hit_on(foe)
        .damaged(foe)
        .by(Ab::ROCK_THROW)
        .assert_any();
    s.expect_status(foe, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(pb).refresh();

    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(700))
        .until_hit_on(foe)
        .damaged(foe)
        .by(Ab::ROCK_THROW)
        .assert_any();
    s.expect_status(foe, StatusFlags::STUNNED);

    // Pulverize pierces BKB to grab & stun and slams for Magical damage; ResetHero cleans up.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(foe)
        .at(arena_east(150))
        .use_item("item_black_king_bar")
        .until_cast();
    assert_dmg_by(&mut s, pb, foe, Ab::PULVERIZE, |s| {
        s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
        s.wait_for_damage_on(pb, foe, 1.5.s());
    });
    s.expect_effect(foe, Ef::PULVERIZE_TARGET);
    s.expect_status(foe, StatusFlags::STUNNED);
    s.hero(pb).reset_hero();
    s.expect_no_effect(foe, Ef::PULVERIZE_TARGET);

    // Lotus reflection of Pulverize does NOT leave reflector disarmed with PULVERIZE_SELF.
    s.hero(pb)
        .at(ARENA_WEST)
        .level(18)
        .learn(Ab::PULVERIZE, 3)
        .refresh();
    s.hero(foe)
        .at(arena_east(150))
        .refresh()
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(0.6.s());
    s.expect_no_effect(foe, Ef::PULVERIZE_SELF);
}

#[test]
fn primal_beast_rock_throw_forward_fragment_hits_525u_past_impact() {
    let (mut s, [pb, centaur, axe]) = arena([
        pb().shard(),
        Seat::dire(HeroId::CENTAUR).east(700),
        Seat::dire(HeroId::AXE).east(1225),
    ]);
    let impact = s.view(centaur).pos;
    s.hero(axe).at(impact + pt(525, 0)).stop();
    let mark = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, impact)
        .until_damage_on(centaur);
    s.wait_until(2.5.s(), "forward Rock Throw fragment hits Axe", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Ab::ROCK_THROW)
            .any()
    });
    s.expect_damaged_by(centaur, mark, centaur, Ab::ROCK_THROW);
}

#[test]
fn primal_beast_onslaught_knocks_back_allies_and_ignores_chasm_stone_aoe() {
    // 1. Full auto-release Onslaught knocks back allied hero on way to hitting Sven.
    let (mut s, [pb, axe, sven]) = arena([
        pb().learn(Ab::ONSLAUGHT, 1),
        Seat::rad(HeroId::AXE).east(250),
        Seat::dire(HeroId::SVEN).east(550),
    ]);
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1000))
        .until_cast();
    let ally_forced = s.observe_until(
        "Onslaught damages Sven after passing Axe",
        |s| s.view(axe).is_forced_moving(),
        |s| {
            s.events_for(pb)
                .since(m)
                .damaged(sven)
                .by(Ab::ONSLAUGHT)
                .any()
        },
    );
    assert!(ally_forced, "Onslaught must knock back allied Axe");

    // 2. Onslaught collision radius ignores Chasm Stone AoE bonus.
    for with_chasm in [false, true] {
        let mut spec = self::pb().learn(Ab::ONSLAUGHT, 1);
        if with_chasm {
            spec = spec.item(ItemId::CHASM_STONE);
        }
        let (mut sc, [pbc, axec, svenc]) = arena([
            spec,
            Seat::dire(HeroId::AXE).east(530),
            Seat::dire(HeroId::SVEN).offset(420, 244),
        ]);
        let log = sc.measure(pbc, |s| {
            s.hero(pbc)
                .cast_on(Ab::ONSLAUGHT, arena_east(1000))
                .until_cast();
            s.wait_effect(pbc, Ef::ONSLAUGHT_RUSH);
            s.wait_effect_end(pbc, Ef::ONSLAUGHT_RUSH);
        });
        log.damaged(axec).by(Ab::ONSLAUGHT).assert_any();
        log.damaged(svenc).by(Ab::ONSLAUGHT).assert_none();
    }
}

#[test]
fn primal_beast_l25_colossal_trample_talent_misimplemented() {
    let measure = |with_talent: bool| -> (i32, i32) {
        let mut spec = pb().level(25).learn(Ab::TRAMPLE, 1);
        if with_talent {
            spec = spec.talent(TalentSlot(7));
        }
        let (mut s, [pb, sven]) = arena([
            spec,
            Seat::dire(HeroId::SVEN)
                .east(120)
                .item(ItemId::DIFFUSAL_BLADE)
                .no_auto_attack(),
        ]);
        s.hero(sven).root_self(10.s());
        let mark = s.checkpoint();
        s.hero(pb).cast(Ab::TRAMPLE).until_cast();
        s.hero(sven)
            .use_item_on(ItemId::DIFFUSAL_BLADE, pb)
            .until_cast();
        let slowed_ms = s.view(pb).move_speed.to_int();
        let _ = s.hero(pb).move_to(arena_east(220));
        s.wait_until(1.5.s(), "Trample stomps Sven", |s| {
            s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by(Ab::TRAMPLE)
                .any()
        });
        let dmg = s
            .events_for(sven)
            .since(mark)
            .damaged(sven)
            .by(Ab::TRAMPLE)
            .amounts()[0];
        (dmg, slowed_ms)
    };
    let ((d0, ms0), (d1, ms1)) = (measure(false), measure(true));
    assert!(
        d1 == d0 && ms1 >= ms0 + 50 && ms1 >= 180,
        "without=({d0},{ms0}), with=({d1},{ms1})"
    );
}

#[test]
fn primal_beast_rock_throw_grants_no_uproar_stacks() {
    let (mut s, [pb, sven]) = arena([
        pb().level(6).learn(Ab::UPROAR, 1).shard(),
        Seat::dire(HeroId::SVEN).east(650).no_auto_attack(),
    ]);
    s.hero(sven).root_self(10.s());
    assert_eq!(s.view(pb).effect_stacks(Ef::UPROAR_STACKS).unwrap_or(0), 0);
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(650))
        .until_hit_on(sven)
        .damaged(sven)
        .by(Ab::ROCK_THROW)
        .assert_any();
    assert_eq!(s.view(pb).effect_stacks(Ef::UPROAR_STACKS), Some(2));
}

#[test]
fn primal_beast_onslaught_cannot_be_cancelled_with_stop() {
    let (mut s, [pb, _]) = arena([
        pb().learn(Ab::ONSLAUGHT, 1),
        Seat::dire(HeroId::SVEN).east(2500),
    ]);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1800))
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    let pos_at_stop = s.view(pb).pos;
    s.hero(pb).stop();
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);
    assert!(dist_units(s.view(pb).pos, pos_at_stop) <= 40);
}

#[test]
fn primal_beast_scepter_uproar_projectiles_never_splinter() {
    let (mut s, [pb, sven]) = arena([
        pb().level(6).learn(Ab::UPROAR, 1).scepter(),
        Seat::dire(HeroId::SVEN).east(150),
    ]);
    s.hero(sven).root_self(10.s());
    let _ = s.hero(sven).attack(pb);
    s.wait_stacks(pb, Ef::UPROAR_STACKS, 1);
    s.hero(sven).stop().at(arena_offset(0, 2500));
    s.hero(pb).cast(Ab::UPROAR).until_cast();

    let seen_ids = RefCell::new(BTreeSet::new());
    let (max_pos_y, min_neg_y) = (Cell::new(0i32), Cell::new(0i32));
    s.wait_until(6.s(), "all 18 Scepter Uproar projectiles finish", |s| {
        let mut active = false;
        for p in &s.view_of(pb).projectiles {
            if p.inflictor == Some(Inflictor::Ability(Ab::UPROAR)) {
                active = true;
                seen_ids.borrow_mut().insert(p.id);
                let dy = (p.pos.y - ARENA_WEST.y).to_int();
                max_pos_y.set(max_pos_y.get().max(dy));
                min_neg_y.set(min_neg_y.get().min(dy));
            }
        }
        !active && seen_ids.borrow().len() >= 18
    });
    assert_eq!(seen_ids.borrow().len(), 18);
    assert!(max_pos_y.get() > 100 && min_neg_y.get() < -100);
}

/// H2-230: Primal Beast Colossal grants +% AoE (1107u at ~4660 HP), NOT flat +23u (923u).
#[test]
fn primal_beast_colossal_grants_percentage_aoe_not_flat() {
    let (mut s, [pb, axe]) = TestServer::arena([
        pb().level(25)
            .learn(Ab::UPROAR, 4)
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(15)
            .item(ItemId::DAGON_5),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(axe)
        .use_item_on(ItemId::DAGON_5, pb)
        .until_effect(pb, Ef::UPROAR_STACKS);
    // 1040u: inside 1107u (+23%), outside 923u (+23 flat).
    s.hero(axe).at(arena_east(1040)).stop();
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    assert!(
        s.view(axe).has_status(StatusFlags::SLOWED)
            || s.view(axe).has_effect_from(Inflictor::Ability(Ab::UPROAR)),
        "Colossal must scale Uproar radius by +% to hit at 1040u (H2-230)"
    );
}

#[test]
fn primal_beast_onslaught_sets_disarmed_and_phased() {
    let (mut s, [pb, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::ONSLAUGHT, 4),
        Seat::dire(HeroId::AXE).east(600).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(pb).cast_on(Ab::ONSLAUGHT, arena_east(600));
    s.advance(0.5.s());

    s.observe(pb).disarmed.assert_true();
    s.observe(pb).phased.assert_true();
}

/// Dota 7.42a: Primal Beast's Colossal retains its slow resistance while Broken by Viper Strike
/// (`1920` max HP -> `19` stacks -> `10% + 19 * 0.75% = 24.25%` slow resistance, yielding ~154 MS
/// instead of ~103.7 MS under Lv3 Viper Strike).
#[test]
fn primal_beast_colossal_retains_slow_resistance_under_break() {
    let (mut s, [viper, pb]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::PRIMAL_BEAST)
            .east(220)
            .level(15)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, pb);
    s.advance(1.35.s());

    s.observe(pb).broken.assert_true();
    // Base MS 305; at this tick Lv3 Viper Strike's decaying slow is 66% (without Colossal:
    // 305 * 34 / 100 = 103.7 MS). Colossal at 1920 max HP has 19 stacks -> 10% + 19 * 0.75%
    // = 24.25% (2425 bp) slow resistance -> effective slow 6600 * 7575 / 10000 = 4999 bp ->
    // 305 * 5001 / 10000 = 152.5305 MS.
    s.observe(pb)
        .move_speed
        .assert_eq(Fixed::from_ratio(305 * 5001, 10_000));
}

/// [Track 1 / Hunter #11] Primal Beast Pulverize pulls victim onto caster's position.
///
/// - Dota `7.42a`: grabbed hero is pulled onto Primal Beast at `ARENA_WEST`.
/// - `DotaOSS`: only applies stun without moving victim (leaves victim 120u away).
/// - Root cause: `crates/dotaoss_server/src/game/systems/primal_beast.rs:588-598`.
#[test]
fn dotaoss_bug_primal_beast_pulverize_pulls_victim_to_caster() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_primal_beast"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("primal_beast_pulverize"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(180)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(pb).cast_on(ab("primal_beast_pulverize"), axe);
    s.advance(0.8.s());

    s.observe(axe).stunned.assert_true();
    s.observe(axe).pos.assert_eq(ARENA_WEST);
}

/// Dota 7.42a leaves Primal Beast's disarmed state clear during Pulverize. `DotaOSS` disarms
/// the caster via `PULVERIZE_SELF` in `crates/dotaoss_server/src/game/systems/primal_beast.rs:570`.
/// Bug class: caster channel state.
#[test]
fn dotaoss_bug_pulverize_does_not_disarm_its_caster() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [beast, axe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .passive(),
        Seat::dire(HeroId::AXE).east(180).passive(),
    ])
    .build();
    s.hero(beast).cast_on(Ab::PULVERIZE, axe).until_cast();
    s.advance(400.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(beast).disarmed.assert_false();
}

/// Dota casts Rock Throw within its minimum landing distance and can damage
/// a nearby enemy. `crates/dotaoss_server/src/game/systems/primal_beast.rs:489`
/// aborts the cast at short aim points.
#[test]
fn dotaoss_bug_rock_throw_casts_at_nearby_aim_points() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [primal_beast, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST).level(18).shard().passive(),
        Seat::dire(HeroId::SVEN).east(450).level(18).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(primal_beast)
        .try_cast_on(Ab::ROCK_THROW, arena_east(450))
        .allow_rejected();
    s.advance(2.1.s());
    s.observe_damage_since(before, foe)
        .by_ability(Ab::ROCK_THROW)
        .assert_gt(0);
}

/// During the Onslaught rush, Dota reduces ordinary walking speed to its
/// movement floor. The rush state at `crates/dotaoss_server/src/game/systems/primal_beast.rs:203`
/// leaves DotaOSS's walking speed unchanged.
#[test]
fn dotaoss_bug_onslaught_suppresses_walking_speed_during_the_rush() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [primal_beast, _]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .learn(Ab::ONSLAUGHT, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(primal_beast)
        .cast_on(Ab::ONSLAUGHT, arena_east(145))
        .until_effect(primal_beast, Ef::ONSLAUGHT_RUSH);
    s.advance(100.ms());
    // The walk speed exported by build 6997 has a 0.001 positive floor.
    s.observe(primal_beast)
        .move_speed
        .assert_eq(dotaoss_proto::Fixed::from_ratio(1, 1000));
}
