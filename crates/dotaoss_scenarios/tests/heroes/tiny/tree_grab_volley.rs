//! Tree Grab, Tree Throw, Tree Grab cleave/splash, and Scepter Tree Volley for Tiny.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

fn tiny() -> Seat {
    Seat::rad(HeroId::TINY)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn tree_grab_rank_sweep_bonus_damage_charges_l10l_l20r_and_undispellable() {
    // L20 Tiny (+19 levels: STR 30+79.8=109.8->109): base avg dmg = 34+109 = 143.
    // Tree Grab R1..R4: mana 40/35/30/25, bonus dmg +10/20/30/40, charges 5/6/7/8, CD 16/13/10/7s.
    // L20R (TalentSlot::of::<5>()): +60 bonus dmg (+100 total -> 243).
    // L10L (TalentSlot::of::<0>()): +3 attacks (8 -> 11 attacks before losing tree).
    // Held tree is undispellable (Basic dispel leaves Ef::TINY_TREE_GRAB intact).
    let (mut s, [hero, lina, oracle]) = TestServer::arena([
        tiny().level(20),
        lina_at(260).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::ORACLE)
            .at(arena_offset(420, 180))
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(hero).attack_damage.assert_eq(143);

    let tree1 = arena_offset(0, 120);
    s.plant_tree(hero, tree1);
    s.hero(hero)
        .learn(Ab::TINY_TREE_GRAB, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree1)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    s.advance(100.ms());
    s.observe(hero)
        .ability(Ab::TINY_TOSS_TREE)
        .level
        .assert_eq(1);
    s.observe(hero).attack_damage.assert_eq(153);
    s.observe(hero)
        .ability(Ab::TINY_TREE_GRAB)
        .cooldown
        .assert_eq(Duration::ZERO);

    // Basic dispel (Oracle Fortune's End) does NOT remove Tree Grab.
    s.hero(oracle).cast_on(Ab::FORTUNES_END, hero).until_cast();
    s.advance(800.ms());
    s.observe(hero).has_effect(Ef::TINY_TREE_GRAB).assert_true();

    // Throwing the tree consumes it and starts R1 16s cooldown.
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS_TREE, arena_east(600))
        .until_cast();
    s.advance(200.ms());
    s.observe(hero)
        .has_effect(Ef::TINY_TREE_GRAB)
        .assert_false();
    s.observe(hero)
        .ability(Ab::TINY_TREE_GRAB)
        .cooldown
        .assert_in(Interval::data(
            "R1 Tree Grab 16s CD starts on throw",
            Duration::from_millis(15_000)..=Duration::from_millis(16_100),
        ));

    // Upgrade to R4 + L20R (+60 dmg) + L10L (+3 charges -> 11) and grab a fresh tree.
    s.hero(hero)
        .learn(Ab::TINY_TREE_GRAB, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    let tree2 = arena_offset(0, -120);
    s.plant_tree(hero, tree2);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree2)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    s.advance(100.ms());
    s.observe(hero)
        .ability(Ab::TINY_TOSS_TREE)
        .level
        .assert_eq(4);
    s.observe(hero).attack_damage.assert_eq(243);

    // Tiny can attack Lina at 260u (beyond 150u melee, within 300u Tree Grab range) without walking.
    s.hero(hero).attack(lina).until_hit().stop();
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Tree Grab 300u attack range hits at 260u without walking",
            fx(0)..=fx(10),
        ),
    );
}

#[test]
fn tree_grab_splash_uses_primary_pre_armor_damage_against_secondary_armor() {
    // Tiny L18 R3 Grow + R4 Tree Grab (~355 atk dmg) hits a 33.5-armor primary Lina
    // (3x Platemail -> 0.332 phys mult -> ~118 dealt) with a 3.5-armor secondary Lina 160u behind.
    // Secondary (100% splash) takes pre-armor atk * 100% * secondary armor (355 * 0.82645 = ~293..296)!
    let (mut s, [hero, front, back]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)]),
        lina_at(160).items([
            "item_platemail",
            "item_platemail",
            "item_platemail",
            "item_vitality_booster",
        ]),
        lina_at(320).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    let tree = arena_offset(0, 120);
    s.plant_tree(hero, tree);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero).attack(front).until_hit().stop();
    s.advance(200.ms());

    s.observe_damage_since(mk, front).assert_in(Interval::data(
        "primary 33.5-armor Lina takes ~118 post-armor",
        112..=125,
    ));
    s.observe_damage_since(mk, back).assert_in(Interval::data(
        "secondary 3.5-armor Lina takes 100% pre-armor splash * 0.82645 = ~293",
        286..=304,
    ));
}

#[test]
fn tree_throw_unit_target_shard_bonus_splash_and_slow() {
    // L18 Tiny R3 Grow + R4 Tree Grab + Shard:
    // base avg dmg = 135 + 180 (Grow) = 315; Tree Throw bonus = +40 (R4) + 50 (Shard) = +90 -> 405!
    // On L1 Lina (3.5 armor -> 0.82645): 405 * 0.82645 = 334.7!
    // Splash Lina at 350u east of primary (inside 400u Shard splash) also takes ~335 dmg + -35% MS slow (188.5 MS)!
    let (mut s, [hero, primary, splash]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .shard(),
        lina_at(500).item("item_vitality_booster"),
        lina_at(850).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    let tree = arena_offset(0, 120);
    s.plant_tree(hero, tree);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS_TREE, primary)
        .until_cast();
    s.advance(900.ms());

    s.observe_damage_since(mk, primary)
        .assert_in(Interval::data(
            "Shard R4 Tree Throw primary dmg (405 * 0.82645 = 334.7)",
            325..=345,
        ));
    s.observe_damage_since(mk, splash).assert_in(Interval::data(
        "Shard R4 Tree Throw splash at 350u (inside 400u)",
        325..=345,
    ));
    s.observe(primary).move_speed.assert_in(Interval::data(
        "Shard Tree Throw -35% MS slow on primary (188.5 MS)",
        fx(187)..=fx(190),
    ));
    s.observe(splash).move_speed.assert_in(Interval::data(
        "Shard Tree Throw -35% MS slow on splash (188.5 MS)",
        fx(187)..=fx(190),
    ));
}

#[test]
fn tree_throw_unit_target_ignores_linkens_sphere() {
    // Unit-targeted Tree Throw does NOT trigger Linken's Sphere (hits primary for full physical dmg).
    let (mut s, [hero, lina]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TREE_GRAB, 4),
        lina_at(500).items(["item_sphere", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    let tree = arena_offset(0, 120);
    s.plant_tree(hero, tree);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero).cast_on(Ab::TINY_TOSS_TREE, lina).until_cast();
    s.advance(900.ms());
    // L7 Tiny (55 STR -> 89 avg) + R4 Tree Grab (+40) = 129 * 0.7298 (6.17 armor w/ Linken's) = ~94 dmg.
    s.observe_damage_since(mk, lina).assert_in(Interval::data(
        "Unit-target Tree Throw ignores Linken's (~94 dmg)",
        88..=102,
    ));
}

#[test]
fn scepter_tree_volley_stun_interrupt_and_first_tree_timeline() {
    // Scepter Tree Volley: 150 mana, 17s CD, 2.5s channel, throws trees every 0.5s within 700u.
    // L18 Tiny R3 Grow + Scepter (+10 STR -> 325) + R4 Tree Grab (+40 = 365) * 0.82645 = ~301.6/tree.
    // Stun interrupt: Storm Bolt ordered at t=0.6s lands around t=1.2s -> 3 trees thrown (~883).
    let (mut s, [hero, lina, sven]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .scepter(),
        lina_at(500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(-260, 200))
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
    ])
    .passive()
    .build();
    for (dx, dy) in [
        (0, 180),
        (0, -180),
        (-180, 0),
        (-180, 180),
        (-180, -180),
        (180, -150),
    ] {
        s.plant_tree(hero, arena_offset(dx, dy));
    }
    s.advance(100.ms());

    let mk_int = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, arena_east(500))
        .until_cast();
    s.advance(600.ms());
    s.hero(sven).cast_on(Ab::STORM_BOLT, hero).until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(mk_int, lina)
        .assert_in(Interval::data(
            "stun-interrupted Tree Volley throws 3 trees (~882)",
            840..=940,
        ));
}

#[test]
fn scepter_tree_volley_full_channel_throws_five_trees_not_six() {
    // Full 2.5s Tree Volley channel (interval 0.5s) throws 5 trees in live Dota 7029 (~1466 dmg),
    // NOT 6 trees (~1746 dmg in dotaoss, which throws at both t=0 and t=2.5s).
    let (mut s, [hero, lina]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .scepter(),
        lina_at(500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    for (dx, dy) in [
        (0, 150),
        (0, -150),
        (-150, 0),
        (-150, 150),
        (-150, -150),
        (150, 150),
    ] {
        s.plant_tree(hero, arena_offset(dx, dy));
    }
    s.advance(100.ms());

    let mk_full = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, arena_east(500))
        .until_cast();
    // In-test control passing in both engines: 17s CD starts and 150 mana spent (903 - 150 = 753).
    s.advance(100.ms());
    s.observe(hero)
        .ability(Ab::TINY_TREE_CHANNEL)
        .cooldown
        .assert_in(Interval::data(
            "Tree Volley 17s CD starts on cast",
            Duration::from_millis(16_000)..=Duration::from_millis(17_100),
        ));
    // Full 2.5s channel (live throws at 0.5/1.0/1.5/2.0/2.5s = 5 trees ~1466;
    // dotaoss also throws at t=0 -> 6 trees ~1746).
    s.advance(3.7.s());
    s.observe_damage_since(mk_full, lina)
        .assert_in(Interval::data(
            "full 5-tree Tree Volley channel (~1466 live vs 1746 dotaoss)",
            1420..=1560,
        ));
}

#[test]
fn scepter_tree_volley_with_shard_adds_shard_50_bonus_damage() {
    // In-test control passing in both engines: Shard Tree Volley applies -35% MS slow (188.5 MS).
    // With Shard + R3 Grow + R4 Tree Grab, 1 Volley tree deals ~335, 50 of it the Shard's (~291 without).
    // The first tree lands anywhere in a third of a second on live, so it is waited for.
    let (mut s, [hero, lina]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .scepter()
            .shard(),
        lina_at(500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.plant_tree(hero, arena_offset(0, 150));
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, arena_east(500))
        .until_cast();
    s.wait_for_damage_on(hero, lina, 2.s());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Shard Tree Volley -35% MS slow (188.5 MS)",
        fx(187)..=fx(190),
    ));
    s.observe_damage_since(mk, lina).assert_in(Interval::data(
        "single Shard Tree Volley tree impact, live 333..=338 in 4 runs",
        325..=355,
    ));
}

#[test]
fn scepter_tree_volley_applies_desolator_attack_modifier() {
    // Live Dota 7029: Scepter Tree Volley trees perform instant attacks that trigger attack
    // modifiers such as Desolator (`modifier_desolator_buff`, -6 armor).
    let (mut s, [hero, foe_ctrl, foe_volley]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .scepter()
            .item("item_desolator"),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(550)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.plant_tree(hero, arena_offset(0, 150));
    s.advance(100.ms());

    // Control: a normal melee attack applies Desolator corruption in both engines.
    s.hero(hero).attack(foe_ctrl).until_hit_on(foe_ctrl);
    s.hero(hero).stop();
    s.observe(foe_ctrl)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();

    // Scepter Tree Volley hitting `foe_volley` at 550u also applies Desolator corruption!
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, arena_east(550))
        .until_cast();
    s.wait_for_damage_on(hero, foe_volley, 2.s());
    s.observe(foe_volley)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    // L1 Pudge base armor is ~2.17; Desolator corruption (-6) drops it to ~-3.83.
    s.observe(foe_volley).armor.assert_in(Interval::data(
        "Desolator -6 armor corruption on L1 Pudge (2.17 -> -3.83)",
        fx(-4)..=fx(-3),
    ));
}

#[test]
fn scepter_tree_volley_does_not_cleave_with_battle_fury() {
    // Live Dota 7.42a: Scepter Tree Volley trees do NOT trigger Battle Fury cleave onto
    // adjacent heroes; each of 3 clustered Pudges takes exactly 5 direct Volley hits (~1640)
    // rather than ~2700 with cleave.
    let (mut s, [hero, p1, p2, p3]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_GROW, 3), (Ab::TINY_TREE_GRAB, 4)])
            .scepter()
            .item("item_bfury"),
        Seat::dire(HeroId::PUDGE).east(500).items(["item_heart"; 4]),
        Seat::dire(HeroId::PUDGE).east(580).items(["item_heart"; 4]),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(540, 70))
            .items(["item_heart"; 4]),
    ])
    .passive()
    .build();
    for (dx, dy) in [
        (0, 150),
        (0, -150),
        (-150, 0),
        (-150, 150),
        (-150, -150),
        (150, 150),
    ] {
        s.plant_tree(hero, arena_offset(dx, dy));
    }
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, arena_east(500))
        .until_cast();
    s.advance(3.7.s());
    for target in [p1, p2, p3] {
        s.observe_damage_since(mk, target)
            .total()
            .assert_in(Interval::data(
                "5 non-cleaving Volley hits with Battle Fury flat damage (~1640..1820, not ~2700 cleaved)",
                1600..=1860,
            ));
    }
}

#[test]
#[ignore = "pv3 RED: a tree thrown at a point flies through the enemies in its way"]
fn a_tree_thrown_at_a_point_strikes_the_first_enemy_in_its_way() {
    let (mut s, [tiny, near, far]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .level(18)
            .learn(Ab::TINY_TREE_GRAB, 4),
        Seat::dire(HeroId::LION).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let tree = arena_offset(0, 200);
    s.plant_tree(tiny, tree);
    s.advance(100.ms());
    s.hero(tiny).cast_on(Ab::TINY_TREE_GRAB, tree).until_cast();
    s.advance(200.ms());
    // Control: he holds it.
    s.observe(tiny).has_effect(Ef::TINY_TREE_GRAB).assert_true();
    let throw = s.checkpoint();
    s.hero(tiny)
        .cast_on(Ab::TINY_TOSS_TREE, arena_east(900))
        .until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(throw, near)
        .total()
        .assert_in(Interval::data(
            "135 of Tiny and 40 through 3 armor",
            143..=153,
        ));
    s.observe_damage_since(throw, far).total().assert_eq(0);
}
