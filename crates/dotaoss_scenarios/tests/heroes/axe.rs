//! End-to-end causal tests for Axe.

use dotaoss_core::{Talent, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason, StatusFlags,
    Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    east,
};

use dotaoss_scenarios::helpers::{
    ab_dmg, ab_hits_over, duel, fx, land_attack, vs_pudge, wait_ab_hits,
};

fn axe(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::AXE, dx, lvl, skills)
}

#[test]
fn axe_base_stats_one_man_army_solo_linger_illusions_break_and_armor_feed() {
    let (mut s, [a, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::PUDGE).east(1200),
        Seat::rad(HeroId::SVEN).east(1400),
    ])
    .build();
    let s1 = s.view(a);
    let exp_armor = dotaoss_core::agility_armor(s1.attributes);
    let exp_str = fx(25) + dotaoss_core::one_man_army_strength(exp_armor);
    assert_eq!((s1.armor, s1.attributes.strength), (exp_armor, exp_str));

    // Allied illusions within 700u do NOT cancel One Man Army.
    s.hero(ally).at(arena_east(200));
    let ills = s.spawn_manta_illusions(ally);
    s.hero(ally).at(arena_east(1400)).stop();
    for u in ills {
        s.unit(u).at(arena_east(200)).hold();
    }
    s.advance(3.5.s());
    assert_eq!(s.view(a).attributes.strength, exp_str);

    // Real ally within 700u lingers 3.0s (half at 1.5s, 0 after 3.0s), then refreshes when leaving.
    s.hero(ally).at(arena_east(200)).hold();
    s.advance(1.5.s());
    // The arrival, stop and hold orders precede the 45-frame window.
    let half = fx(25) + (exp_str - fx(25)).mul_ratio(90 - 3 - 45, 90);
    assert_eq!(s.view(a).attributes.strength, half);
    s.advance(1.7.s());
    assert_eq!(s.view(a).attributes.strength, fx(25));
    s.hero(ally).at(arena_east(900)).hold();
    s.wait_until(0.5.s(), "OMA refreshes", |s| {
        s.view(a).attributes.strength == exp_str
    });

    // Berserker's Call bonus armor (+15) feeds One Man Army (+7.5 STR) + HP regen.
    s.hero(a).level(7).learn(Ab::BERSERKERS_CALL, 4);
    let l7 = s.view(a);
    let (arm0, str0, reg0) = (l7.armor, l7.attributes.strength, l7.hp_regen);
    s.hero(a).cast(Ab::BERSERKERS_CALL).until_cast();
    let called = s.view(a);
    assert_eq!(
        (called.armor, called.attributes.strength),
        (arm0 + fx(15), str0 + Fixed::from_ratio(15, 2))
    );
    let d_reg = (rules::HP_REGEN_PER_STRENGTH * called.attributes.strength
        - rules::HP_REGEN_PER_STRENGTH * str0)
        * fx(rules::TICKS_PER_SECOND as i32);
    assert_eq!(called.hp_regen - reg0, d_reg);

    // Wait for Call expiry, then Break disables OMA; L20R +15 STR applies cleanly.
    s.wait_until(4.s(), "Call armor ends", |s| s.view(a).armor == arm0);
    let (pa, ps) = (s.view(a).armor, s.view(a).attributes.strength);
    s.break_passives(a, 4.s());
    assert_eq!(
        s.view(a).attributes.strength,
        ps - dotaoss_core::one_man_army_strength(pa)
    );

    s.hero(a).level(20);
    let str_t = s.view(a).attributes.strength;
    s.hero(a).talent(Talent::Strength15);
    assert_eq!(s.view(a).attributes.strength, str_t + fx(15));
}

#[test]
fn berserkers_call_taunt_blocks_orders_pierces_immunity_ends_on_death_and_shard() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .learn(Ab::BERSERKERS_CALL, 4)
            .talent(Talent::BerserkersCallArmor)
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4),
    ])
    .build();
    s.activate_bkb(foe);
    let arm0 = s.view(a).armor;
    s.hero(a).cast(Ab::BERSERKERS_CALL).until_cast();
    assert!(s.view(foe).is_taunted());
    assert_eq!(s.view(a).armor, arm0 + fx(25));
    s.expect_no_effect(foe, Ef::BATTLE_HUNGER);

    s.hero(foe)
        .try_move_to(arena_east(1500))
        .expect_rejected(RejectReason::Disabled);
    s.hero(foe)
        .try_cast_on(Ab::MEAT_HOOK, ARENA_WEST)
        .expect_rejected(RejectReason::Disabled);

    let m = s.checkpoint();
    s.wait_until(2.s(), "taunted foe attacks Axe", |s| {
        s.events_for(a)
            .since(m)
            .damaged(a)
            .by_source_seat(foe)
            .total()
            > 0
    });
    s.hero(a).suicide();
    s.wait_death(a);
    assert!(!s.view(foe).is_taunted());
}

#[test]
fn berserkers_call_radius_talent_aoe_bonus_and_shard_battle_hunger() {
    let (mut s, [a, foe]) = axe(360, 25, &[(Ab::BERSERKERS_CALL, 4), (Ab::BATTLE_HUNGER, 2)]);
    s.hero(a).shard().cast(Ab::BERSERKERS_CALL).until_cast();
    assert!(!s.view(foe).is_taunted());

    s.hero(a)
        .refresh_hero(true, false)
        .talent(Talent::BerserkersCallRadius)
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    assert!(s.view(foe).is_taunted());
    s.expect_effect(foe, Ef::BATTLE_HUNGER);
    assert_eq!(
        ab_hits_over(&mut s, a, foe, Ab::BATTLE_HUNGER, 0.65.s()),
        [8]
    );
}

#[test]
fn battle_hunger_tick_timing_pure_dps_facing_slow_kill_removal_dispel_l10_and_shard() {
    let (mut s, [a, foe]) = axe(500, 15, &[(Ab::BATTLE_HUNGER, 1)]);
    s.hero(a).disarm_self(60.s());
    s.hero(foe).face_toward(a).hold();
    let ms0 = s.view(foe).move_speed;

    let m = s.checkpoint();
    s.hero(a)
        .cast_on(Ab::BATTLE_HUNGER, foe)
        .until_effect(foe, Ef::BATTLE_HUNGER);
    s.hero(a).hold();
    assert_eq!(s.view(foe).move_speed, ms0);
    assert_eq!(
        wait_ab_hits(&mut s, a, m, foe, Ab::BATTLE_HUNGER, 1.s())[0],
        6
    );

    // Turning away triggers 16% slow; L10L grants MS buff to Axe.
    s.hero(foe).move_to(arena_east(1100));
    s.wait_until(0.6.s(), "16% facing-away slow", |s| {
        s.view(foe).move_speed < ms0
    });
    s.hero(foe).hold();

    let axe_ms0 = s.view(a).move_speed;
    s.hero(a).talent(Talent::BattleHungerMoveSpeed);
    s.wait_until(0.5.s(), "L10L MS buff", |s| s.view(a).move_speed > axe_ms0);

    // Killing any unit removes Battle Hunger and drops Axe's MS buff.
    let fpos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(a, Team::Radiant, east(fpos, 80));
    s.unit(creep).damage(500, DamageKind::Pure);
    s.hero(foe).attack(creep);
    s.wait_effect_end(foe, Ef::BATTLE_HUNGER);
    s.wait_effect_end(a, Ef::BATTLE_HUNGER_SELF_MOVESPEED);
    assert_eq!(s.view(a).move_speed, axe_ms0);

    // Without Shard recast refreshes; with Shard stacks independently; basic dispellable.
    s.wtf(true);
    s.hero(a)
        .learn(Ab::BATTLE_HUNGER, 3)
        .talent(Talent::BattleHungerDps)
        .cast_on(Ab::BATTLE_HUNGER, foe)
        .until_cast()
        .cast_on(Ab::BATTLE_HUNGER, foe)
        .until_cast();
    assert_eq!(
        ab_hits_over(&mut s, a, foe, Ab::BATTLE_HUNGER, 0.6.s()).len(),
        1
    );

    s.hero(a)
        .shard()
        .cast_on(Ab::BATTLE_HUNGER, foe)
        .until_cast();
    assert!(ab_hits_over(&mut s, a, foe, Ab::BATTLE_HUNGER, 0.6.s()).len() >= 2);
    s.activate_lotus(foe);
    s.wait_effect_end(foe, Ef::BATTLE_HUNGER);
}

#[test]
fn counter_helix_counts_an_attack_that_misses_axe_and_spins_on_it() {
    let (mut s, [a, foe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(130)
            .items(["item_heart", "item_hyperstone"]),
        Seat::rad(HeroId::TINKER)
            .offset(0, 350)
            .level(7)
            .learn(Ab::LASER, 4)
            .held(),
    ])
    .build();
    s.hero(foe).attack(a);
    s.wait_stacks(a, Ef::COUNTER_HELIX, 3);
    s.hero(foe).hold();

    s.hero(tinker)
        .cast_on(Ab::LASER, foe)
        .until_effect(foe, Ef::TINKER_LASER_BLIND)
        .hold();
    let m = s.checkpoint();
    s.hero(foe).attack(a);
    let hits = wait_ab_hits(&mut s, a, m, foe, Ab::COUNTER_HELIX, 3.s());
    assert_eq!(
        s.events_for(a)
            .since(m)
            .damaged(a)
            .by_source_seat(foe)
            .total(),
        0
    );
    assert_eq!(hits, [160]);
    assert_eq!(s.view(a).effect_stack_count(Ef::COUNTER_HELIX), 0);
}

#[test]
fn axes_own_missed_attacks_count_nothing_even_with_scepter() {
    let (mut s, [a, foe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter()
            .items(["item_hyperstone"; 2])
            .held(),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
        Seat::dire(HeroId::TINKER)
            .offset(0, 350)
            .level(7)
            .learn(Ab::LASER, 4)
            .passive(),
    ])
    .build();
    s.hero(tinker)
        .cast_on(Ab::LASER, a)
        .until_effect(a, Ef::TINKER_LASER_BLIND)
        .hold();
    s.hero(foe).at(arena_east(130)).hold();
    let m = s.checkpoint();
    s.hero(a).attack(foe);
    s.advance(2.5.s());
    s.expect_effect(a, Ef::TINKER_LASER_BLIND);
    assert_eq!(s.view(a).effect_stack_count(Ef::COUNTER_HELIX), 0);
    assert_eq!(ab_dmg(&s, a, m, foe, Ab::COUNTER_HELIX), 0);
}

#[test]
fn counter_helix_deterministic_counter_vanguard_block_cd_break_and_scepter() {
    let (mut s, [a, foe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .talent(Talent::CounterHelixDamage)
            .item(ItemId::VANGUARD)
            .held(),
        Seat::dire(HeroId::PUDGE).east(130).items([
            "item_heart",
            "item_heart",
            "item_heart",
            "item_hyperstone",
        ]),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .build();
    s.activate_bkb(foe);

    let m = s.checkpoint();
    s.hero(foe).attack(a);
    s.wait_stacks(a, Ef::COUNTER_HELIX, 3);
    assert_eq!(ab_dmg(&s, a, m, foe, Ab::COUNTER_HELIX), 0);
    assert_eq!(
        wait_ab_hits(&mut s, a, m, foe, Ab::COUNTER_HELIX, 3.s()),
        [200]
    );
    s.hero(foe).hold();

    s.break_passives(a, 4.s());
    let mb = s.checkpoint();
    s.hero(foe).attack(a);
    s.advance(3.2.s());
    s.hero(foe).hold();
    assert_eq!(ab_dmg(&s, a, mb, foe, Ab::COUNTER_HELIX), 0);
    s.wait_status_end(a, StatusFlags::BROKEN);

    let fdmg0 = s.view(foe).attack_damage;
    s.hero(a)
        .scepter()
        .item("item_moon_shard")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .attack(foe);
    s.wait_stacks(foe, Ef::COUNTER_HELIX_DAMAGE_REDUCTION, 5);
    s.advance(2.s());
    assert_eq!(
        s.view(foe)
            .effect_stacks(Ef::COUNTER_HELIX_DAMAGE_REDUCTION),
        Some(5)
    );
    assert_eq!(s.view(foe).attack_damage, fdmg0);
}

#[test]
fn counter_helix_scepter_reduces_only_physical_damage_to_axe_after_block() {
    let (mut s, [a, bb, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter()
            .items(["item_vanguard", "item_moon_shard", "item_hyperstone"]),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(130)
            .level(15)
            .learn(Ab::QUILL_SPRAY, 4)
            .items(["item_heart", "item_heart", "item_dagon", "item_relic"])
            .held(),
        Seat::rad(HeroId::LION)
            .east(260)
            .level(20)
            .items([ItemId::HEART; 2])
            .held(),
    ])
    .build();
    let quill = |s: &mut TestServer| {
        s.hero(bb).face_toward(a);
        let m = s.checkpoint();
        s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
        ab_dmg(s, a, m, a, Ab::QUILL_SPRAY)
    };
    let dagon = |s: &mut TestServer| {
        s.hero(bb)
            .use_item_on(ItemId::DAGON, a)
            .until_hit_on(a)
            .damage_on(a)
    };

    let (q0, d0, atk_a0, atk_ally0) = (
        quill(&mut s),
        dagon(&mut s),
        land_attack(&mut s, bb, a),
        land_attack(&mut s, bb, ally),
    );
    s.hero(ally).at(arena_east(900)).hold();
    s.wait_for_effect_end(a, Ef::BRISTLEBACK_QUILL_SPRAY, 16.s());
    s.hero(a).set_pools(100, 100).attack(bb);
    s.wait_stacks(bb, Ef::COUNTER_HELIX_DAMAGE_REDUCTION, 5);
    s.hero(a).hold();
    s.hero(bb).refresh_hero(true, true);

    assert!(land_attack(&mut s, bb, a) * 2 < atk_a0);
    assert_eq!((quill(&mut s), dagon(&mut s)), (q0, d0));
    s.hero(ally).at(arena_east(260)).set_pools(100, 100).hold();
    // The two independent rolls span the base damage spread before positive armor.
    let difference = dotaoss_testkit::Interval::attack_difference(&s.view(bb));
    difference.assert_contains(land_attack(&mut s, bb, ally) - atk_ally0, "attack on ally");
}

#[test]
fn culling_blade_threshold_kill_reset_boost_permanent_armor_and_non_hero_cases() {
    let (mut s, [a, foe, ally, dazzle]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::CULLING_BLADE, 1)
            .talent(Talent::CullingBladeBoostDuration),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::rad(HeroId::SVEN).east(400),
        Seat::dire(HeroId::DAZZLE)
            .offset(120, 300)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
    ])
    .build();

    // Above threshold: no kill, no reset, no boost.
    s.set_hp(foe, 400);
    s.hero(a).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(s.is_alive(foe) && !s.view(a).ability_ready(Ab::CULLING_BLADE));
    s.expect_no_effect(ally, Ef::CULLING_BLADE_BOOST);

    // Exact threshold (275) executes through Shallow Grave, resets CD, grants 9s boost + perm armor.
    s.hero(a).refresh_hero(true, true);
    s.set_hp(foe, 275);
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, foe).until_cast();
    let (ally_arm0, axe_arm0) = (s.view(ally).armor, s.view(a).armor);
    s.hero(a).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(!s.is_alive(foe) && s.view(a).ability_ready(Ab::CULLING_BLADE));
    s.expect_effect(ally, Ef::CULLING_BLADE_BOOST);
    assert_eq!(s.view(ally).armor, ally_arm0 + fx(10));
    let bdur = s
        .view(ally)
        .effect_duration(Ef::CULLING_BLADE_BOOST)
        .unwrap();
    assert!(bdur >= 8.9.s() && bdur <= 9.1.s());

    // Basic dispel removes boost; permanent armor remains (+1 at R1, +2 at R2).
    s.hero(dazzle)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, ally);
    s.wait_effect_end(ally, Ef::CULLING_BLADE_BOOST);
    s.hero(dazzle)
        .refresh_hero(true, false)
        .use_item_on(ItemId::CYCLONE, a);
    s.wait_effect_end(a, Ef::CULLING_BLADE_BOOST);
    s.wait_effect_end(a, Ef::CYCLONE);
    assert_eq!(s.view(a).armor, axe_arm0 + fx(1));
    s.hero(a).level(18).learn(Ab::CULLING_BLADE, 2);
    assert_eq!(
        s.view(a).effect_stacks(Ef::CULLING_BLADE_PERMANENT),
        Some(1)
    );
    assert_eq!(dotaoss_core::culling_blade_armor_bonus(1, 2), fx(2));

    // Creep kill does NOT reset CD or grant permanent stack.
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(120));
    s.unit(creep).damage(460, DamageKind::Pure);
    s.hero(a).cast_on(Ab::CULLING_BLADE, creep).until_cast();
    assert!(s.try_unit_view(creep).is_none() && !s.view(a).ability_ready(Ab::CULLING_BLADE));
    assert_eq!(
        s.view(a).effect_stacks(Ef::CULLING_BLADE_PERMANENT),
        Some(1)
    );

    assert!(
        !dotaoss_core::effect_def(Ef::ONE_MAN_ARMY)
            .unwrap()
            .kept_through_death
    );
    assert!(
        dotaoss_core::effect_def(Ef::BATTLE_HUNGER_SELF_MOVESPEED)
            .unwrap()
            .kept_through_death
    );

    // L25L +150 threshold executes 600 HP enemy hero.
    s.hero(a)
        .level(25)
        .talent(Talent::CullingBladeDamage)
        .refresh_hero(true, true);
    s.hero(dazzle).at(arena_east(120));
    s.set_hp(dazzle, 600);
    s.hero(a).cast_on(Ab::CULLING_BLADE, dazzle).until_cast();
    assert!(!s.is_alive(dazzle));
}

#[test]
fn culling_blade_against_aegis_reincarnation_does_not_reset_or_grant_stack() {
    let (mut s, [a, foe]) = axe(120, 6, &[(Ab::CULLING_BLADE, 1)]);
    s.hero(foe).item(ItemId::AEGIS);
    s.set_hp(foe, 200);
    s.hero(a).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(s.player(foe).is_reincarnating() && !s.view(a).ability_ready(Ab::CULLING_BLADE));
    s.expect_no_effect(a, Ef::CULLING_BLADE_BOOST);
    assert_eq!(s.view(a).effect_stack_count(Ef::CULLING_BLADE_PERMANENT), 0);
}

#[test]
fn culling_blade_starts_full_cooldown_at_cast_commit() {
    let (mut s, [a, foe]) = axe(150, 6, &[(Ab::CULLING_BLADE, 1)]);
    s.hero(a).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    let cd = s.view(a).ability_cooldown_remaining(Ab::CULLING_BLADE);
    assert!(cd >= 79.5.s() && cd <= 80.s());
}

#[test]
fn axe_counter_helix_scepter_keeps_enemy_attacks_against_other_heroes_intact() {
    let (mut s, [a, tiny, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(arena_offset(130, 0))
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::rad(HeroId::TINY).at(arena_offset(250, 150)),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .seed(7)
    .master_key([7; 32])
    .build();
    s.hero(a)
        .attack(lina)
        .until_effect_within(lina, Ef::COUNTER_HELIX_DAMAGE_REDUCTION, 6.5.s())
        .stop();
    let hit = |s: &mut TestServer, def: SeatHandle| {
        let d = land_attack(s, lina, def);
        s.expect_effect(lina, Ef::COUNTER_HELIX_DAMAGE_REDUCTION);
        d
    };
    assert_eq!(s.view(tiny).armor, Fixed::ZERO);
    assert!(hit(&mut s, tiny) >= s.view(lina).attack_damage_min - 16);
    s.hero(lina).item(ItemId::RAPIER);
    let floor = dotaoss_core::mitigate(
        s.view(lina).attack_damage_min - 16,
        DamageKind::Physical,
        s.view(a).armor,
        0,
    );
    assert!(hit(&mut s, a) < floor);
}

#[test]
fn axe_one_man_army_strength_fades_while_allied_hero_is_nearby() {
    let (mut s, [a, lina, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_platemail"),
        Seat::rad(HeroId::LINA).east(-1500),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.advance(0.2.s());
    let alone = s.view(a).attributes.strength;
    s.hero(lina).at(arena_east(-160));
    s.advance(1.5.s());
    let half = s.view(a).attributes.strength;
    s.advance(2.s());
    let with_ally = s.view(a).attributes.strength;
    assert_eq!(with_ally, fx(25));
    assert!(alone > with_ally && with_ally < half && half < alone);
}

#[test]
fn axe_culling_blade_kill_on_spirit_bear_resets_cooldown_and_grants_buff() {
    let (mut s, [a, ld]) = duel(
        HeroId::AXE,
        HeroId::LONE_DRUID,
        200,
        6,
        &[(Ab::CULLING_BLADE, 1)],
    );
    s.hero(ld)
        .root_self(15.s())
        .disarm_self(15.s())
        .cast(Ab::SPIRIT_BEAR)
        .until_cast();
    let bear = s.wait_spawn(ld, "Spirit Bear", |u| u.kind == UnitKind::CreepHero);
    s.unit(bear)
        .at(arena_east(120))
        .root_self(10.s())
        .disarm_self(10.s())
        .set_pools(5, 100);
    let bear_a = s
        .find_unit(a, |u| u.kind == UnitKind::CreepHero)
        .expect("bear");
    s.hero(a).cast_on(Ab::CULLING_BLADE, bear_a).until_cast();
    s.wait_gone(bear_a);
    assert!(s.view(a).ability_ready(Ab::CULLING_BLADE));
    s.expect_effect(a, Ef::CULLING_BLADE_BOOST);
}

#[test]
fn axe_one_man_army_inactive_when_spawned_near_ally() {
    let (mut s, [axe, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(15).no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(260).level(15).no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(800)
            .level(15)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.5.s());
    // Lv15 Axe without One Man Army has exact 1440 max HP (no unearned spawn linger bonus).
    s.observe(axe).hp.assert_eq(1440);
}

#[test]
fn culling_blade_reaches_a_creep_187_units_away_without_walking() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .facing(arena_east(187))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(187));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(axe)
        .try_cast_on(Ab::CULLING_BLADE, creep)
        .expect_accepted();
    // Cast point 0.3 s.
    s.advance(400.ms());
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_gt(0.ms());
}
