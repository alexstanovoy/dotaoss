//! Base stats, level growth, Flesh Heap innate (`pudge_innate_graft_flesh`), and Meat Shield
//! (`pudge_flesh_heap`) tests for Pudge (`npc_dota_hero_pudge`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn pudge_base_stats_l1_to_l30_and_l10r_armor() {
    // Base stats: STR 25 + 3.0/lvl, AGI 13 + 1.4/lvl, INT 16 + 1.8/lvl;
    // base armor 0 (+AGI/6), base dmg 45..51 (avg 48 + STR), base HP 200 (+20/STR),
    // base Mana 75 (+12/INT), MS 280.
    // L1:  STR 25  -> HP 700,  INT 16 -> Mana 267, AGI 13 -> armor 13/6, avg dmg 73
    // L10: STR 52  -> HP 1240, INT 32 -> Mana 459, avg dmg 100; + L10R (+5 armor)
    // L20: STR 82  -> HP 1840, INT 50 -> Mana 675, avg dmg 130
    // L30: STR 112 -> HP 2440, INT 68 -> Mana 891, avg dmg 160
    let (mut s, [p, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(p).max_hp.assert_eq(700);
    s.observe(p).max_mana.assert_eq(267);
    s.observe(p)
        .armor
        .assert_ratio(13, 6, "L1 Pudge armor = 13/6");
    s.observe(p).move_speed.assert_eq(fx(280));
    s.observe(p).attack_damage.assert_eq(73);

    s.hero(p).level(10);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(1240);
    s.observe(p).max_mana.assert_eq(459);
    s.observe(p).attack_damage.assert_eq(100);
    // L10 AGI = 13 + 9*1.4 = 25.6 -> armor 25.6/6 = 4.267; + L10R (+5 armor) = 9.267!
    s.hero(p).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(p)
        .armor
        .assert_in(Interval::data("L10 + L10R armor (~9.27)", fx(9)..=fx(10)));

    s.hero(p).level(20);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(1840);
    s.observe(p).max_mana.assert_eq(675);
    s.observe(p).attack_damage.assert_eq(130);

    s.hero(p).level(30);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2440);
    s.observe(p).max_mana.assert_eq(891);
    s.observe(p).attack_damage.assert_eq(160);
}

#[test]
#[ignore = "pv3 RED: Pudge Flesh Heap innate (pudge_innate_graft_flesh) reports ability level 0 instead of 1 on wire"]
fn pudge_flesh_heap_innate_level_is_1_at_spawn() {
    // Probe innate ability level of pudge_innate_graft_flesh at spawn in live Dota 7029 vs dotaoss.
    let (mut s, [p, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(700);
    s.observe(p).ability(Ab::MEAT_HOOK).level.assert_eq(0);
    s.observe(p).ability(Ab::FLESH_HEAP).level.assert_eq(1);
}

#[test]
fn flesh_heap_innate_stacking_range_credited_kill_aegis_break_l25l_retroactive_and_death() {
    // Flesh Heap innate: +2 STR/stack (+40 max HP, +2 dmg) on enemy hero death within 450u
    // OR credited kill at any range; 0 stacks from creeps, far uncredited enemy deaths, allies,
    // or Aegis deaths; persists through Break and death; L25L (1.5x -> +3 STR/stack) applies
    // retroactively to existing stacks!
    let (mut s, [p, ally_killer, foe_near, foe_far, foe_aegis]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .learn(Ab::MEAT_HOOK, 4)
            .item("item_energy_booster"),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, -200)
            .items(["item_dagon_5", "item_energy_booster"]),
        Seat::dire(HeroId::LINA).level(1).east(300),
        Seat::dire(HeroId::LINA).level(1).east(700),
        Seat::dire(HeroId::LINA)
            .level(1)
            .offset(0, 220)
            .item("item_aegis"),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(p, Team::Dire, arena_offset(140, -140));
    s.unit(creep).hold();
    s.advance(100.ms());

    // L25 Pudge: STR 25 + 24*3 = 97 -> max_hp 2140, avg dmg 145.
    s.observe(p).max_hp.assert_eq(2140);
    s.observe(p).attack_damage.assert_eq(145);

    // 1. Creep kill grants 0 stacks; Aegis death within 450u grants 0 stacks!
    s.hero(ally_killer)
        .use_item_on("item_dagon_5", creep)
        .until_hit();
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2140);

    s.hero(ally_killer).refresh_hero(true, true);
    s.set_hp(foe_aegis, 100);
    s.hero(ally_killer)
        .use_item_on("item_dagon_5", foe_aegis)
        .until_hit();
    s.advance(5.5.s());
    s.observe(foe_aegis).alive.assert_true();
    s.observe(p).max_hp.assert_eq(2140);
    s.observe(p).attack_damage.assert_eq(145);

    // 2. Real enemy hero kill within 450u (by ally!) grants 1 stack (+2 STR -> 2180 HP, 147 dmg).
    s.hero(ally_killer).refresh_hero(true, true);
    s.set_hp(foe_near, 100);
    s.hero(ally_killer)
        .use_item_on("item_dagon_5", foe_near)
        .until_hit();
    s.wait_death(foe_near);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2180);
    s.observe(p).attack_damage.assert_eq(147);

    // 3. Credited kill outside 450u (700u Meat Hook!) grants 2nd stack (+2 STR -> 2220 HP, 149 dmg)!
    s.set_hp(foe_far, 100);
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(700))
        .until_damage_on(foe_far);
    s.wait_death(foe_far);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2220);
    s.observe(p).attack_damage.assert_eq(149);

    // 4. Existing stacks persist through Break, and learning L25L (1.5x -> 3 STR/stack)
    //    retroactively increases 2 stacks from +4 STR to +6 STR (attack_damage 149 -> 151 immediately;
    //    note: live Dota 7029 lags max_hp until next stat recalc on the 3rd stack -> 2320 HP!).
    s.hero(foe_aegis).control(p, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2220);
    s.wait_status_end(p, dotaoss_proto::StatusFlags::BROKEN);

    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(p).attack_damage.assert_eq(151);

    // 5. Gaining a 3rd stack while Broken succeeds (+3 STR -> 9 total STR -> 2320 HP, 154 dmg)!
    s.hero(foe_aegis).control(p, ControlKind::Break, 4.s());
    s.hero(ally_killer).refresh_hero(true, true);
    s.set_hp(foe_aegis, 100);
    s.advance(100.ms());
    s.hero(ally_killer)
        .use_item_on("item_dagon_5", foe_aegis)
        .until_hit();
    s.wait_death(foe_aegis);
    s.advance(100.ms());
    s.observe(p).max_hp.assert_eq(2320);
    s.observe(p).attack_damage.assert_eq(154);
}

#[test]
fn meat_shield_ranks_block_duration_rot_mitigation_dispel_l25l_and_ignore_channel() {
    // Meat Shield (`pudge_flesh_heap`):
    //   damage_block: 8/14/20/26 (L25L 1.5x -> 39), duration: 4/5/6/7s,
    //   mana: 65/70/75/80, CD: 20/19/18/17s, undispellable, IGNORE_CHANNEL (does NOT cancel TP!).
    //   Blocks every damage instance (including Rot self-damage and enemy spells!).
    // L25 Pudge + Energy Booster: INT 16+24*1.8 = 59.2 -> 59 -> max_mana = 75 + 59*12 + 250 = 1033.
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .learn(Ab::ROT, 4)
            .items(["item_energy_booster", "item_tpscroll"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(350)
            .items(["item_dagon", "item_energy_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 mana cost (1033 - 65/70/75/80) and CD (20/19/18/17s).
    for (exp_mana_left, exp_cd_ms) in [
        (1033 - 65, 20_000u64),
        (1033 - 70, 19_000),
        (1033 - 75, 18_000),
        (1033 - 80, 17_000),
    ] {
        s.hero(p).learn(Ab::MEAT_SHIELD, 1).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
        s.observe(p).mana.assert_in(Interval::data(
            "Meat Shield rank remaining mana",
            (exp_mana_left - 3)..=(exp_mana_left + 3),
        ));
        s.observe(p)
            .ability(Ab::MEAT_SHIELD)
            .cooldown
            .assert_in(Interval::data(
                "Meat Shield rank CD",
                Duration::from_millis(exp_cd_ms - 300)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.observe(p).has_effect(Ef::MEAT_SHIELD).assert_true();
    }

    // 2. R4 Meat Shield (26 block) completely negates R4 Rot self-damage (24 raw -> ~16 post-MR < 26)!
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
    let mk_rot = s.checkpoint();
    s.hero(p).cast(Ab::ROT);
    s.advance(1.0.s());
    s.observe_damage_since(mk_rot, p).assert_eq(0);
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());

    // 3. Undispellable (Strong dispel leaves buff intact), lasts 7s at R4 (active at 6.5s, gone at 7.3s).
    s.dispel(p, true, true);
    s.advance(100.ms());
    s.observe(p).has_effect(Ef::MEAT_SHIELD).assert_true();
    s.advance(5.2.s());
    s.observe(p).has_effect(Ef::MEAT_SHIELD).assert_true();
    s.advance(1.0.s());
    s.observe(p).has_effect(Ef::MEAT_SHIELD).assert_false();

    // 4. L25L (1.5x -> 39 block) vs enemy Dagon 1 (400 Magical):
    //    First measure baseline Dagon 1 damage without Meat Shield, then with L25L Meat Shield!
    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    // L25 Pudge INT 59 -> MR ~0.3225 -> 400 * 0.6775 = 271!
    let mk_base = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", p).until_hit();
    s.observe_damage_since(mk_base, p).assert_in(Interval::data(
        "Control: Dagon 1 without Meat Shield (271)",
        266..=276,
    ));

    s.hero(foe).refresh_hero(true, true);
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
    let mk_blk = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", p).until_hit();
    // 271 - 39 = 232 (post-MR block) vs (400-39)*0.6775 = 245 (pre-MR block)!
    s.observe_damage_since(mk_blk, p).assert_in(Interval::data(
        "L25L Meat Shield (39 block) reduces Dagon 1 (232)",
        227..=237,
    ));

    // 5. IGNORE_CHANNEL: casting Meat Shield during TP Scroll does NOT cancel TP!
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.5.s());
    s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
    s.observe(p).has_effect(Ef::MEAT_SHIELD).assert_true();
    s.advance(3.2.s());
    s.observe(p).pos.assert_within(
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
        Interval::data(
            "Meat Shield preserves TP Scroll to Radiant fountain",
            fx(0)..=fx(400),
        ),
    );
}
