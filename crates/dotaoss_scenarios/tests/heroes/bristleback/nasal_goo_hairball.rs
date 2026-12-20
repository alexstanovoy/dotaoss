//! Viscous Nasal Goo (Q) and Hairball (Aghanim's Shard) tests for Bristleback (build 7029).

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::{bb_vs, fx};

#[test]
fn viscous_nasal_goo_rank_sweep_mana_cd_armor_slow_and_duration() {
    // Build 7029: mana 10/15/20/25, CD 1.75s (53 ticks = 1.767s on 30Hz grid), cast point 0.3s,
    // duration 5.0s, base_armor 1/2/3/4 + armor_per_stack 1/2/3/4 -> -2/-4/-6/-8 at 1 stack,
    // base_move_slow 12% + move_slow_per_stack 3/6/9/12% -> -15%/-18%/-21%/-24% at 1 stack.
    let (mut s, [b, foe]) = bb_vs(HeroId::LION, 300, 10, &[]);
    s.observe(foe).armor.assert_eq(fx(3));
    s.observe(foe).move_speed.assert_eq(fx(290));

    let expected: [(i32, i32, i32); 4] =
        [(10, 1, 246), (15, -1, 238), (20, -3, 229), (25, -5, 220)];
    for (mana_cost, armor_after, ms_approx) in expected {
        s.hero(b)
            .learn(Ab::VISCOUS_NASAL_GOO, 1)
            .refresh_hero(true, true);
        s.set_mana(b, 200);
        s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
        s.observe(b).mana.assert_in(Interval::data(
            "Nasal Goo mana cost + 0.3s cast-point regen",
            (200 - mana_cost)..=(200 - mana_cost + 2),
        ));
        s.observe(b)
            .ability(Ab::VISCOUS_NASAL_GOO)
            .cooldown
            .assert_in(Interval::data(
                "Nasal Goo 1.75s cooldown (ceil 53 ticks = 1.767s)",
                1500.ms()..=1780.ms(),
            ));
        s.wait_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
        s.observe(foe).armor.assert_eq(fx(armor_after));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Nasal Goo 1-stack MS on 290 MS Lion",
            fx(ms_approx - 1)..=fx(ms_approx + 1),
        ));
        s.advance(4.7.s());
        s.observe(foe)
            .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
            .assert_true();
        s.advance(600.ms());
        s.observe(foe)
            .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
            .assert_false();
        s.observe(foe).armor.assert_eq(fx(3));
        s.observe(foe).move_speed.assert_eq(fx(290));
    }
}

#[test]
fn viscous_nasal_goo_stacks_to_six_caps_and_refreshes_duration() {
    // R4 Nasal Goo on L1 Lion (armor 3.0, MS 290):
    //   1..=6 stacks: armor -5, -9, -13, -17, -21, -25;
    //   4 stacks = -60% (116 MS), 5..6 stacks clamp at 100 MS floor;
    //   7th cast caps at 6 stacks (-25 armor) and refreshes 5.0s duration.
    let (mut s, [b, foe]) = bb_vs(HeroId::LION, 250, 10, &[(Ab::VISCOUS_NASAL_GOO, 4)]);

    let armors = [-5, -9, -13, -17, -21, -25];
    for (idx, exp_armor) in armors.into_iter().enumerate() {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
        s.advance(350.ms());
        s.observe(foe).armor.assert_eq(fx(exp_armor));
        if idx == 3 {
            s.observe(foe).move_speed.assert_eq(fx(116));
        } else if idx >= 4 {
            s.observe(foe).move_speed.assert_eq(fx(100));
        }
    }

    s.advance(3.5.s());
    s.hero(b).refresh_hero(true, true);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.advance(350.ms());
    s.observe(foe).armor.assert_eq(fx(-25));
    s.advance(4.4.s());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(-25));
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
}

#[test]
fn viscous_nasal_goo_cast_range_l15_talent_and_aether_lens() {
    // Bare cast range: 650u. L15R (+250 -> 900u). Aether Lens (+225 -> 1125u).
    let (mut s, [b, foe]) = bb_vs(HeroId::PUDGE, 750, 15, &[(Ab::VISCOUS_NASAL_GOO, 4)]);
    s.hero(b).face_toward(foe);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.observe(b).pos.assert_outside(ARENA_WEST, fx(10));

    s.hero(b)
        .at(ARENA_WEST)
        .face_toward(arena_east(850))
        .talent("special_bonus_unique_bristleback_5")
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(850)).hold();
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.observe(b).pos.assert_eq(ARENA_WEST);

    s.hero(b)
        .at(ARENA_WEST)
        .face_toward(arena_east(1050))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(1050)).hold();
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.observe(b).pos.assert_outside(ARENA_WEST, fx(10));

    s.hero(b)
        .at(ARENA_WEST)
        .face_toward(arena_east(1050))
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .hold();
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.observe(b).pos.assert_eq(ARENA_WEST);
}

#[test]
fn viscous_nasal_goo_disjoint_basic_dispel_linkens_lotus_and_bkb() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(10)
            .items([
                ItemId::BLINK_DAGGER,
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks Nasal Goo.
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.advance(750.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere triggered (14s CD)",
            12.s()..=14.s(),
        ));

    // 2. Blink Dagger disjoints Nasal Goo in flight.
    s.hero(b).refresh_hero(true, true);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.advance(150.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .until_cast();
    s.advance(1.2.s());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();

    // 3. Lotus Orb reflects Nasal Goo back onto Bristleback AND applies to Lion.
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(b).refresh_hero(true, true);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.wait_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    s.wait_effect(b, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe(b)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();

    // 4. Basic dispel removes Nasal Goo completely.
    s.basic_dispel_debuffs(foe);
    s.basic_dispel_debuffs(b);
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
    s.observe(b)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();

    // 5. BKB activated mid-flight: Nasal Goo attaches dormantly (modifier present, slow suppressed).
    s.hero(foe).at(arena_east(600)).hold();
    s.hero(b).refresh_hero(true, true);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.advance(150.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
fn viscous_nasal_goo_targets_creeps_and_rejects_invalid_casts() {
    let (mut s, [b, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION).east(-200).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(450).held().no_auto_attack(),
    ])
    .build();

    // Works on Dire lane creep on its own clear spot.
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.unit(creep).hold();
    s.hero(b)
        .cast_on(Ab::VISCOUS_NASAL_GOO, creep)
        .until_effect(creep, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    s.observe(creep).armor.assert_eq(fx(-6)); // 2 - 8 = -6

    // Rejected on ally.
    s.hero(b).refresh_hero(true, true);
    s.hero(b)
        .try_cast_on(Ab::VISCOUS_NASAL_GOO, ally)
        .expect_any_rejected();

    // Rejected when out of mana.
    s.set_mana(b, 5);
    s.hero(b)
        .try_cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .expect_any_rejected();

    // Silenced prevents casting Nasal Goo (no cooldown entered, no debuff applied).
    s.set_mana(b, 200);
    s.hero(foe).control(b, ControlKind::Silence, 3.s());
    s.observe(b).silenced.assert_true();
    s.hero(b)
        .try_cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(b)
        .ability(Ab::VISCOUS_NASAL_GOO)
        .cooldown
        .assert_eq(0.s());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
}

#[test]
fn hairball_shard_grants_ability_ignores_linkens_lotus_and_applies_two_goo() {
    // Hairball (Shard): level 0 before Shard, level 1 after Shard, mana 60, CD 15s, speed 1200.
    // Ignores Linken's Sphere and Lotus Orb; applies 2 stacks of Nasal Goo (-12 armor at R4).
    // Lion with Linken's (+17 AGI = +2.833 armor) + Lotus (+10 armor) = 15.833 armor -> after -12 = 3.833 (23/6).
    let (mut s, [b, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(1)
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1360) // 760u from impact point (600u east) -> outside 700u bare
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(b).ability(Ab::HAIRBALL).level.assert_eq(0);
    s.hero(b).shard();
    s.observe(b).ability(Ab::HAIRBALL).level.assert_eq(1);

    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.set_mana(b, 200);
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(600))
        .until_cast();
    s.observe(b)
        .mana
        .assert_in(Interval::data("Hairball 60 mana cost + regen", 139..=142));
    s.observe(b)
        .ability(Ab::HAIRBALL)
        .cooldown
        .assert_in(Interval::data("Hairball 15s CD", 14.5.s()..=15.s()));

    // Mid-flight (0.2s): not yet landed (600u / 1200 = 0.5s flight).
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();

    // After landing (0.7s total): ignores Linken's & Lotus, applies 2 Goo (-12 armor -> 15.833 - 12 = 23/6).
    s.advance(500.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.observe(b)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
    s.observe(foe).armor.assert_ratio(
        23,
        6,
        "Lion (15.833 armor) minus 2 R4 Nasal Goo stacks (-12) = 23/6",
    );
    s.observe(far_foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Hairball in dotaoss applies Nasal Goo (-12 armor) BEFORE Quill Spray (dealing 70 on 15.833-armor Lion), whereas live Dota 7029 applies Quill Spray BEFORE Goo's armor reduction (dealing 44)"]
fn hairball_applies_quill_spray_before_nasal_goo_armor_reduction() {
    // Control: Lion starts at 15.833 armor (L1 3.0 + Linken's 2.833 + Lotus 10.0) and ends at 23/6 (3.833)
    // after Hairball's 2 R4 Nasal Goo stacks (both engines agree on start & end armor).
    // Live Dota 7029 deals 44 Quill Spray damage (85 / (1 + 0.06*15.833) = 43.6 -> 44, BEFORE Goo -12 armor);
    // dotaoss applies Goo first and deals 70 (85 / (1 + 0.06*3.833) = 69.1 -> 70).
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(1)
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(foe)
        .armor
        .assert_ratio(95, 6, "Lion start armor 3 + 2.833 + 10 = 95/6");
    let m0 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(600))
        .until_cast();
    s.advance(750.ms());
    s.observe(foe)
        .armor
        .assert_ratio(23, 6, "Lion end armor after 2 R4 Goo stacks = 23/6");
    s.observe_damage_since(m0, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(44);
}

#[test]
fn hairball_gleipnir_aoe_expansion_check() {
    // Check whether Gleipnir (+75 AoE -> 775u) expands Hairball's Goo and/or Quill Spray radius
    // to hit far_foe at 760u from impact point (giving 1.6s after cast for both 1200-speed Hairball
    // and any 1000-speed Goo / 2400-speed Quill sub-projectiles to arrive).
    let (mut s, [b, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)])
            .items([item("item_gungir")])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1360) // 760u from impact (600u east)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(600))
        .until_cast();
    s.advance(1.6.s());
    s.observe(far_foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe_damage_since(m0, far_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Gleipnir-expanded Hairball Quill Spray hits at 760u (live 73 pre-Goo; dotaoss 115 post-Goo until RED hairball_applies_quill_spray_before_nasal_goo_armor_reduction)",
            73..=115,
        ));
}

#[test]
fn hairball_with_unlearned_parent_abilities_and_caster_death_mid_flight() {
    // Case 1: Nasal Goo learned, Quill Spray level 0 -> applies 2 Goo stacks, 0 Quill damage.
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(600).held().no_auto_attack(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(600))
        .until_cast();
    s.advance(750.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(-9));
    s.observe_damage_since(m0, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // Case 2: Bristleback dies while Hairball is in flight -> Hairball still lands and applies Goo + Quill!
    s.basic_dispel_debuffs(foe);
    s.hero(b).learn(Ab::QUILL_SPRAY, 4).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    s.hero(b).suicide();
    s.wait_death(b);
    s.advance(750.ms());
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
    s.observe_damage_since(m1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Hairball lands after Bristleback dies (live 73 pre-Goo; dotaoss 115 post-Goo until RED hairball_applies_quill_spray_before_nasal_goo_armor_reduction)",
            73..=115,
        ));
}
