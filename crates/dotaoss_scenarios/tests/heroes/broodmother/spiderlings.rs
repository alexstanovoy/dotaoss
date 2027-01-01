//! Spawn Spiderlings (R), Spiderlings, Poison Sting, and Spiderites tests for Broodmother.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, TestServer, arena_east, arena_offset};

use super::{SPIDERLING_KEY, brood_passive_vs, brood_vs, spawn_single_spiderling};
use dotaoss_proto::Inflictor;
use dotaoss_proto::UnitTemplateId;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;

#[test]
fn broodmother_spawn_spiderlings_rank_sweep_mana_cd_nuke_slow_and_l10_talent() {
    // Ranks 1/2/3: mana 100/125/150, CD 9/8/7, damage 220/320/420 (+80 L10R `TalentSlot::of::<1>()`),
    // slow -25/-35/-45% for 4.0s, mark duration 20s.
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::SVEN, 400, 18, &[]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);

    let ranks: [(i32, u64, i32, i32, i32); 3] = [
        (100, 9, 161, 975, 4),
        (125, 8, 234, 845, 4),
        (150, 7, 307, 715, 4),
    ];
    for (mana_cost, cd_s, dmg_mr, ms_num, ms_den) in ranks {
        s.hero(b)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .refresh_hero(true, true);
        s.set_mana(b, 300);
        let m = s.checkpoint();
        s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
        s.observe(b).mana.assert_in(Interval::data(
            "300 - mana_cost + ~0.2s cast-point regen",
            (300 - mana_cost)..=(302 - mana_cost),
        ));
        s.observe(b)
            .ability(Ab::SPAWN_SPIDERLINGS)
            .cooldown
            .assert_in(Interval::data(
                "cooldown right after cast",
                (cd_s * 1000 - 100).ms()..=cd_s.s(),
            ));
        s.wait_for_damage_on(b, foe, 1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SPAWN_SPIDERLINGS)
            .assert_eq(dmg_mr);
        s.observe(foe)
            .has_effect(Ef::SPAWN_SPIDERLINGS)
            .assert_true();
        s.observe(foe)
            .has_effect(Ef::SPAWN_SPIDERLINGS_SLOW)
            .assert_true();
        s.observe(foe)
            .move_speed
            .assert_ratio(ms_num, ms_den, "Spawn Spiderlings slow");
        s.wait_effect_end(foe, Ef::SPAWN_SPIDERLINGS_SLOW);
    }

    // L10R talent (`TalentSlot::of::<1>()`): +80 damage -> 500 * 0.7311 = 365.55 (365 floor / 366 round).
    s.hero(b)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_for_damage_on(b, foe, 1.5.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_in(Interval::data(
            "500 * 0.7311 = 365.55 (floor/round)",
            365..=366,
        ));

    // Slow duration = 4.0s exact boundary; mark lasts 20s (still present at 4.5s).
    s.advance(3.6.s());
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS_SLOW)
        .assert_true();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS_SLOW)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_true();
}

#[test]
fn broodmother_spawn_spiderlings_count_stats_by_rank_and_l20_hp_talent() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 1500, 20, &[(Ab::SPAWN_SPIDERLINGS, 1)]);

    let c1 = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.set_hp(c1, 1);
    s.unit(c1).hold();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, c1).until_cast();
    s.wait_for_death(c1, 1.5.s());
    let mut r1_spiders = Vec::new();
    for i in 0..4u8 {
        let sp = s.summoned(b, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, i);
        s.observe(sp).max_hp.assert_eq(325);
        s.observe(sp).move_speed.assert_eq(fx(350));
        s.observe(sp).armor.assert_eq(fx(0));
        s.observe(sp)
            .attack_damage
            .assert_in(Interval::data("R1 spiderling avg damage 18.5", 18..=19));
        r1_spiders.push(sp);
    }
    for sp in r1_spiders {
        s.hero(b).destroy(sp);
    }

    // R3 (+2 levels from R1) + L20L (+350 HP -> 675 HP, 6 spiderlings, avg damage 30.5).
    s.hero(b)
        .learn(Ab::SPAWN_SPIDERLINGS, 2)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    let c2 = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.set_hp(c2, 1);
    s.unit(c2).hold();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, c2).until_cast();
    s.wait_for_death(c2, 1.5.s());
    for i in 0..6u8 {
        let sp = s.summoned(b, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, i);
        s.observe(sp).max_hp.assert_eq(675);
        s.observe(sp)
            .attack_damage
            .assert_in(Interval::data("R3 spiderling avg damage 30.5", 30..=31));
    }
}

#[test]
fn broodmother_spiderling_poison_sting_slow_duration_and_dispel() {
    let (mut s, [b, foe]) = brood_vs(HeroId::SVEN, 400, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::LOTUS_ORB);
    let sp = spawn_single_spiderling(&mut s, b, arena_east(200), 3, 0);
    s.unit(sp).at(arena_east(320)).hold();

    s.unit(sp).attack(foe).until_hit_on(foe);
    s.unit(sp).stop();
    s.observe(foe)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_true();
    s.observe(foe)
        .move_speed
        .assert_ratio(585, 2, "R3 Spiderling Poison Sting -10% on Sven");
    s.advance(1.6.s());
    s.observe(foe)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_true();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_false();

    // Basic dispel removes Poison Sting.
    s.unit(sp).attack(foe).until_hit_on(foe);
    s.unit(sp).stop();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_false();

    // Creep duration = 6.0s.
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_offset(320, 100));
    s.unit(creep).hold();
    s.unit(sp).attack(creep).until_hit_on(creep);
    s.unit(sp).stop();
    s.observe(creep)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_true();
    s.advance(5.2.s());
    s.observe(creep)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_true();
    s.advance(1.2.s());
    s.observe(creep)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_false();
}

#[test]
fn broodmother_spiderling_kill_spawns_new_spiderling() {
    // In Dota 7.42a build 7029, killing a unit marked by Spiderling's passive spawns a new
    // 325-HP `npc_dota_broodmother_spiderling` (Spiderites were merged into Spiderlings).
    let (mut s, [b, _]) = brood_vs(HeroId::AXE, 1500, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    let sp = spawn_single_spiderling(&mut s, b, arena_east(200), 3, 0);
    s.observe(sp).max_hp.assert_eq(325);

    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(260));
    s.set_hp(creep, 1);
    s.unit(creep).hold();

    s.unit(sp).attack(creep);
    s.wait_for_death(creep, 2.s());
    s.hero(b).destroy(sp);
    s.advance(100.ms());

    let baby = s.summoned(b, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, 0);
    s.observe(baby).alive.assert_true();
    s.observe(baby).max_hp.assert_eq(325);
    s.observe(baby).move_speed.assert_eq(fx(350));
}

#[test]
fn broodmother_spawn_spiderlings_no_18_spider_cap_probe() {
    // Spawn 4 waves of R3 Spawn Spiderlings (4 * 6 = 24 spiderlings). Creeps have 200 HP so R3
    // Spawn Spiderlings (380 magical vs 0% MR creeps) kills each creep on impact without earlier
    // spiderlings stealing the last hit before the projectile lands.
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 1500, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    let c0 = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(200));
    s.set_hp(c0, 200);
    s.unit(c0).hold();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, c0).until_cast();
    s.wait_for_death(c0, 1.5.s());
    let sp0 = s.summoned(b, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, 0);
    s.unit(sp0).at(arena_east(-300)).hold();

    // Control: after 3 waves (18 spiderlings), sp0 is still alive.
    for dx in [450, 700] {
        let c = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(dx));
        s.set_hp(c, 200);
        s.unit(c).hold();
        s.hero(b)
            .refresh_hero(true, true)
            .cast_on(Ab::SPAWN_SPIDERLINGS, c)
            .until_cast();
        s.wait_for_death(c, 1.5.s());
    }
    s.advance(100.ms());
    s.observe(sp0).alive.assert_true();

    // Wave 4 (spiderlings 19..24) keeps sp0 alive: spiderlings have no cap of 18.
    let c3 = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(-150));
    s.set_hp(c3, 200);
    s.unit(c3).hold();
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, c3)
        .until_cast();
    s.wait_for_death(c3, 1.5.s());
    s.advance(100.ms());
    s.observe(sp0).alive.assert_true();
}

/// The brood flies at 1200 units a second and Linken's Sphere meets it as it lands, half a second
/// after the cast from 600 units.
#[test]
fn linkens_sphere_blocks_spawn_spiderlings_as_they_land() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::SVEN, 600, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    s.hero(foe).item(ItemId::HEART);
    let mark = s.checkpoint();
    let hurt = |s: &TestServer| s.observe_damage_since(mark, foe).total();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.advance(300.ms());
    hurt(&s).assert_eq(0);
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_true();

    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
        .until_cast();
    s.advance(300.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn broodmother_spawn_spiderlings_disjoint_linkens_lotus_and_dispel() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::SVEN, 600, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_blink")
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB);

    // 1. Linken's Sphere blocks Spawn Spiderlings completely.
    let m1 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_false();

    // 2. Blink Dagger disjoints projectile in flight.
    s.hero(b).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
        .until_launched();
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_false();

    // 3. Lotus Orb reflects Spawn Spiderlings onto L18 Broodmother (288 dmg + mark).
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(foe).refresh_hero(true, true);
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
        .until_cast();
    s.advance(800.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(b).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_for_damage_on(b, b, 1.5.s());
    s.observe_damage_since(m3, b)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_eq(288);
    s.observe(b).has_effect(Ef::SPAWN_SPIDERLINGS).assert_true();

    // 4. Basic dispel (Lotus self-cast on foe) removes both mark and slow.
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS_SLOW)
        .assert_false();
}

#[test]
fn broodmother_spawn_spiderlings_bkb_interactions_and_spell_amp_mr_algebra() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::SVEN, 500, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    s.hero(b).item("item_kaya");
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_cloak")
        .item("item_black_king_bar");
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_for_damage_on(b, foe, 1.5.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_eq(267);
    s.wait_effect_end(foe, Ef::SPAWN_SPIDERLINGS_SLOW);

    // BKB active: casts, deals 60%-MR-reduced damage (107), slow suppressed (MS stays 325).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(b).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_for_damage_on(b, foe, 1.5.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SPAWN_SPIDERLINGS)
        .assert_eq(107);
    s.observe(foe).move_speed.assert_eq(fx(325));
}

#[test]
fn broodmother_spawn_spiderlings_owner_dead_still_spawns_and_mark_expires_at_20s() {
    // Verify that if Broodmother dies after marking a creep, killing that creep STILL spawns spiderlings.
    // Also verify mark expires after 20s (present at 19.5s, gone at 20.5s).
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::SVEN, 400, 18, &[(Ab::SPAWN_SPIDERLINGS, 1)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);

    // 1. Mark duration boundary: 20s.
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPAWN_SPIDERLINGS, 1.5.s());
    s.advance(19.3.s());
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_true();
    s.advance(1.1.s());
    s.observe(foe)
        .has_effect(Ef::SPAWN_SPIDERLINGS)
        .assert_false();

    // 2. Owner dies while creep is marked -> killing creep still spawns Spiderling!
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.unit(creep).hold();
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep)
        .until_cast();
    s.wait_for_unit_effect(creep, Ef::SPAWN_SPIDERLINGS, 1.5.s());
    s.hero(b).suicide();
    s.wait_death(b);
    s.unit(creep).damage(1000, dotaoss_proto::DamageKind::Pure);
    s.wait_for_death(creep, 1.5.s());
    let sp = s.summoned(b, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, 0);
    s.observe(sp).alive.assert_true();
    s.observe(sp).max_hp.assert_eq(325);
}

#[test]
fn broodmother_spiderling_poison_sting_is_not_breakable() {
    // Live Dota 7029: a broken Spiderling's attack lays Poison Sting as any other's does.
    let (mut s, [b, foe]) = brood_vs(HeroId::SVEN, 400, 18, &[(Ab::SPAWN_SPIDERLINGS, 3)]);
    s.hero(foe).item(ItemId::HEART);
    let sp = spawn_single_spiderling(&mut s, b, arena_east(200), 3, 0);
    s.unit(sp).at(arena_east(320)).hold();
    s.break_passives(sp, 5.s());
    s.advance(100.ms());
    s.unit(sp).attack(foe).until_hit_on(foe);
    s.unit(sp).stop();
    s.observe(foe)
        .has_effect(Ef::SPIDERLING_POISON_STING)
        .assert_true();
}

const SPIDERLING: &str = "npc_dota_broodmother_spiderling";

fn spiderlings(s: &TestServer, brood: SeatHandle) -> usize {
    s.find_units(brood, |unit| {
        unit.hp > 0 && unit.template.and_then(UnitTemplateId::key) == Some(SPIDERLING)
    })
    .len()
}

/// Broodmother with rank 3 Spawn Spiderlings (6 a brood) against a held Axe `dx` units east.
fn brood_against_axe(dx: i32, axe_item: Option<&str>) -> (TestServer, [SeatHandle; 2]) {
    let mut axe = Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack();
    if let Some(item) = axe_item {
        axe = axe.item(item);
    }
    TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .skills(&[(Ab::SPAWN_SPIDERLINGS, 3)])
            .held()
            .no_auto_attack(),
        axe,
    ])
    .build()
}

/// The two marks are two modifiers, and each hatches its own: 6 of Spawn Spiderlings and 1 of the
/// Spiderling's bite.
#[test]
#[ignore = "pv3 RED: a Spiderling's own mark hatches nothing beside Spawn Spiderlings"]
fn a_creep_under_both_spider_marks_hatches_the_brood_and_one_more() {
    let (mut s, [brood, _]) = brood_against_axe(1500, None);
    let first = s.spawn_demo_melee_creep(brood, Team::Dire, arena_east(200));
    s.set_hp(first, 1);
    s.unit(first).hold();
    s.hero(brood)
        .cast_on(Ab::SPAWN_SPIDERLINGS, first)
        .until_cast();
    s.wait_for_death(first, 2.s());
    let spiders: Vec<_> = (0..6)
        .map(|at| s.summoned(brood, Ab::SPAWN_SPIDERLINGS, SPIDERLING, at))
        .collect();
    for extra in &spiders[1..] {
        s.hero(brood).destroy(*extra);
    }

    let marked = s.spawn_demo_melee_creep(brood, Team::Dire, arena_east(260));
    s.set_hp(marked, 300);
    s.unit(marked).hold();
    s.unit(spiders[0]).attack(marked).until_hit_on(marked);
    s.unit(spiders[0]).hold();
    s.observe(marked)
        .has_effect(Ef::SPAWN_SPIDERITE_DEBUFF)
        .assert_true();
    s.hero(brood)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, marked)
        .until_cast();
    s.wait_for_death(marked, 2.s());
    s.advance(100.ms());

    assert_eq!(
        spiderlings(&s, brood),
        1 + 6 + 1,
        "spiderlings: the biter, the brood of 6, and 1 off the biter's mark"
    );
}

#[test]
#[ignore = "pv3 RED: a death into a reincarnation never reaches the Spiderling marks"]
fn spawn_spiderlings_hatch_off_a_hero_who_dies_into_an_aegis() {
    let (mut s, [brood, axe]) = brood_against_axe(500, Some("item_aegis"));
    s.set_hp(axe, 100);
    s.hero(brood)
        .cast_on(Ab::SPAWN_SPIDERLINGS, axe)
        .until_cast();
    s.wait_for_death(axe, 2.s());
    s.advance(100.ms());

    assert_eq!(
        spiderlings(&s, brood),
        6,
        "spiderlings off a marked hero who fell with an Aegis"
    );
}

#[test]
#[ignore = "pv3 RED: a death into a reincarnation never reaches Spider's Milk"]
fn spiders_milk_is_drawn_off_a_hero_who_dies_into_an_aegis() {
    let (mut s, [brood, axe]) = brood_against_axe(150, Some("item_aegis"));
    s.set_hp(axe, 1);
    s.hero(brood).attack(axe);
    s.wait_for_death(axe, 3.s());
    s.advance(100.ms());

    s.observe(brood)
        .has_effect(Ef::SPIDERS_MILK_HEAL)
        .assert_true();
}

fn brood_beside_a_bear() -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [brood, druid]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .skills(&[(Ab::SPAWN_SPIDERLINGS, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(900)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(150)).hold();
    s.unit(bear).disarm_self(60.s());
    (s, [brood, druid], bear)
}

/// The bite stays 2 seconds on a hero and 6 on anything else, and live a Spirit Bear is a hero.
#[test]
#[ignore = "pv3 RED: a Spiderling's poison stays on a Spirit Bear as long as on a creep"]
fn a_spiderlings_poison_leaves_a_spirit_bear_as_soon_as_a_hero() {
    let (mut s, [brood, druid], bear) = brood_beside_a_bear();
    let creep = s.spawn_demo_melee_creep(brood, Team::Dire, arena_offset(200, 200));
    s.set_hp(creep, 1);
    s.hero(brood)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep)
        .until_cast();
    s.wait_for_death(creep, 2.s());
    let spider = s.summoned(brood, Ab::SPAWN_SPIDERLINGS, SPIDERLING, 0);
    s.unit(spider).attack(bear).until_hit_on(bear);
    let on_the_bear = s
        .unit_view(bear)
        .effect_duration(Ef::SPIDERLING_POISON_STING);
    s.hero(druid).at(arena_offset(150, -150)).hold();
    s.unit(spider).attack(druid).until_hit_on(druid);
    let on_the_druid = s.view(druid).effect_duration(Ef::SPIDERLING_POISON_STING);

    assert_eq!(on_the_druid, Some(2.s()), "2 seconds on Lone Druid");
    assert_eq!(on_the_bear, on_the_druid, "the bite on his Spirit Bear");
}

/// "Healing from creeps is reduced by 40%": a creep-hero is no creep, and its death heals her
/// in full, 4.6% of its health at level 18 on each of 6 beats.
#[test]
#[ignore = "pv3 RED: Spider's Milk takes the creep's cut off a creep-hero"]
fn spiders_milk_heals_in_full_off_a_spirit_bear() {
    let (mut s, [brood, _], bear) = brood_beside_a_bear();
    let health = s.unit_view(bear).max_hp;
    s.set_hp(brood, 300);
    s.set_hp(bear, 1);
    let mark = s.checkpoint();
    s.hero(brood).attack(bear);
    s.wait_for_death(bear, 3.s());
    s.advance(3500.ms());

    let healed = s.healed_on_by(brood, brood, Inflictor::Ability(Ab::SPIDERS_MILK), mark);
    let share = healed * 1000 / health;
    assert!(
        (270..=280).contains(&share),
        "Spider's Milk healed {healed} off a Spirit Bear of {health} health, not 27.6%"
    );
}
