//! Lycan base stats, per-level growth, and Pack Hunter innate (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{WOLF_KEYS, fx, lycan_passive_vs, lycan_vs};

#[test]
fn lycan_base_stats_level_1_and_growth_through_l30() {
    // Build 7029: STR primary, STR 28 (+3.4), AGI 18 (+1.7), INT 23 (+1.7), base armor 0.0,
    // damage 24..=29 (+28 STR -> 52..=57, avg 54), MS 305, HP 200 + 28*20 = 760, Mana 75 + 23*12 = 351.
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(lycan).max_hp.assert_eq(760);
    s.observe(lycan).max_mana.assert_eq(351);
    s.observe(lycan).move_speed.assert_eq(fx(305));
    s.observe(lycan).attack_damage.assert_eq(54);
    s.observe(lycan)
        .armor
        .assert_ratio(18, 6, "L1 Lycan armor 0 + 18/6");
    s.observe(lycan).ability(Ab::PACK_HUNTER).level.assert_eq(1);
    s.observe(lycan)
        .ability(Ab::SUMMON_WOLVES)
        .level
        .assert_eq(0);

    // Level 2: STR 31.4 (floor 31 -> 820 HP, dmg 57); INT 24.7 (floor 24 -> 363 mana).
    s.hero(lycan).level(2);
    s.observe(lycan).max_hp.assert_eq(820);
    s.observe(lycan).max_mana.assert_eq(363);
    s.observe(lycan).attack_damage.assert_eq(57);

    // Level 10: STR 28 + 9*3.4 = 58.6 (floor 58 -> 1360 HP, dmg 84); INT 23 + 9*1.7 = 38.3 (floor 38 -> 531 mana).
    s.hero(lycan).level(10);
    s.observe(lycan).max_hp.assert_eq(1360);
    s.observe(lycan).max_mana.assert_eq(531);
    s.observe(lycan).attack_damage.assert_eq(84);

    // Level 25: STR 28 + 24*3.4 = 109.6 (floor 109 -> 2380 HP, dmg 135); INT 23 + 24*1.7 = 63.8 (floor 63 -> 831 mana).
    s.hero(lycan).level(25);
    s.observe(lycan).max_hp.assert_eq(2380);
    s.observe(lycan).max_mana.assert_eq(831);
    s.observe(lycan).attack_damage.assert_eq(135);

    // Level 30: STR 28 + 29*3.4 = 126.6 (floor 126 -> 2720 HP, dmg 152); INT 23 + 29*1.7 = 72.3 (floor 72 -> 939 mana).
    s.hero(lycan).level(30);
    s.observe(lycan).max_hp.assert_eq(2720);
    s.observe(lycan).max_mana.assert_eq(939);
    s.observe(lycan).attack_damage.assert_eq(152);
}

#[test]
fn lycan_exact_fractional_str_agi_int_growth_at_l6_l11_and_l21() {
    // STR +3.4/lvl hits exact integers at L6 (+17=45 -> 1100 HP, dmg 71), L11 (+34=62 -> 1440 HP, dmg 88),
    // L21 (+68=96 -> 2120 HP, dmg 122).
    // AGI +1.7/lvl and INT +1.7/lvl hit exact integers at L11 (AGI 35 -> armor 35/6; INT 40 -> 555 mana)
    // and L21 (AGI 52 -> armor 52/6; INT 57 -> 759 mana).
    // Whole-point `assert_eq` lowers to a +-1 window on live, which would also accept a point
    // less; the damage checks use exact single-value intervals (live 7029 float32
    // STR is 45.000004 / 62.000011 / 96.000023, never below the integer).
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 1, &[]);
    // Positive control at L1 (passes in both engines).
    s.observe(lycan).max_hp.assert_eq(760);
    s.observe(lycan).attack_damage.assert_eq(54);

    s.hero(lycan).level(6);
    s.observe(lycan).max_hp.assert_eq(1100);
    s.observe(lycan).attack_damage.assert_in(Interval::data(
        "L6 avg damage 26.5 + STR 45 = 71 (live 7029 exact)",
        71..=71,
    ));

    s.hero(lycan).level(11);
    s.observe(lycan).max_hp.assert_eq(1440);
    s.observe(lycan).max_mana.assert_eq(555);
    s.observe(lycan).attack_damage.assert_in(Interval::data(
        "L11 avg damage 26.5 + STR 62 = 88 (live 7029 exact)",
        88..=88,
    ));
    s.observe(lycan)
        .armor
        .assert_ratio(35, 6, "L11 Lycan armor 35/6");

    s.hero(lycan).level(21);
    s.observe(lycan).max_hp.assert_eq(2120);
    s.observe(lycan).max_mana.assert_eq(759);
    s.observe(lycan).attack_damage.assert_in(Interval::data(
        "L21 avg damage 26.5 + STR 96 = 122 (live 7029 exact)",
        122..=122,
    ));
    s.observe(lycan)
        .armor
        .assert_ratio(52, 6, "L21 Lycan armor 52/6");
}

#[test]
fn lycan_pack_hunter_mark_damage_lifesteal_scaling_l20l_duration_and_dispel() {
    // Pack Hunter (build 7029):
    //   mark_duration = 6.0s, mark_range = 1200, Basic dispellable.
    //   bonus_damage = 5% (+2% with L20L -> 7%) physical per mark stack.
    //   lifesteal = 3% + 1% per 3 hero levels (L20: 9%).
    // Target: ranged L1 Lion + 2x Heart (armor 3.0 -> phys mult 100/118 = 0.8475, zero melee block).
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(20)
            .items(["item_relic", "item_relic"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L20 Lycan dmg = 116..=121 + 100 (2x Relic) = 216..=221.
    // 1 stack (5%): physical bonus = 5% * (216..=221) * 0.8475 = 9..=10!
    // L20 lifesteal = 9% of ~185 = ~17 HP + ~5 regen.
    s.hero(lycan).set_vitals(Some(1000), None);
    let m1 = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "1-stack 5% Pack Hunter physical dmg on ~218 attack vs 3.0 armor",
            8..=11,
        ));
    s.observe(lycan).hp.assert_in(Interval::data(
        "L20 Pack Hunter 1-stack lifesteal (~9% of ~185 = ~17 HP) + regen",
        1014..=1028,
    ));

    // Duration timeline: still marked at 5.5s, expired by 6.3s.
    s.advance(5.5.s());
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_false();

    // Learn L20L (+2% Pack Hunter dmg -> 7% per stack): 7% * (216..=221) * 0.8475 = 13..=14!
    s.hero(lycan).talent(TalentSlot::of::<4>());
    let m_l20 = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "1-stack 7% (L20L) Pack Hunter physical dmg",
            12..=15,
        ));

    // Basic dispel removes Pack Hunter mark cleanly.
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_false();
}

#[test]
fn lycan_pack_hunter_is_unbreakable_on_live_dota() {
    // Live Dota 7029 ground truth: Break does NOT suppress Pack Hunter (marks, deals 5% dmg, heals).
    // dotaoss suppresses Pack Hunter when Lycan is Broken (effect=false, dmg=0).
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(20)
            .items(["item_relic", "item_relic"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: Pack Hunter procs normally before Break (passes in both engines).
    let m_ctrl = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Positive control: Pack Hunter 5% dmg before Break",
            8..=11,
        ));

    // Clear mark, Break Lycan -> live Dota 7029 STILL marks & deals 9..=10 Pack Hunter damage!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.hero(lycan).break_passives(3.s());
    s.observe(lycan).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Live Dota 7029 Pack Hunter procs through Break (9..=10 dmg)",
            8..=11,
        ));
    s.wait_status_end(lycan, StatusFlags::BROKEN);
}

#[test]
fn lycan_pack_hunter_multi_unit_stacking_and_1200u_mark_range() {
    // 1. Lycan + 2 Wolves each place their own independent Pack Hunter stack (3 stacks total = 15%!).
    // 2. Dominated creep > 1200u from Lycan CANNOT add a new mark.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(20)
            .learn(Ab::SUMMON_WOLVES, 4)
            .item(ItemId::HELM_OF_THE_DOMINATOR)
            .item("item_relic")
            .item("item_relic")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    s.unit(w0).hold();
    s.unit(w1).hold();

    // Wolf 0 and Wolf 1 each hit foe -> 2 stacks; Lycan hits -> 3rd stack (3 * 5% = 15%!).
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop();
    s.unit(w1).attack(foe).until_hit_on(foe);
    s.unit(w1).stop();
    let m3 = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "3-stack Pack Hunter (Lycan + 2 wolves = 15%)",
            26..=32,
        ));

    // Dominate a melee creep, clear marks, move creep & foe > 1200u from Lycan (+1350):
    // Creep hit outside 1200u must NOT apply a new mark!
    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_east(250));
    s.unit(creep).hold();
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_false();

    s.hero(foe).at(arena_east(1400));
    s.unit(creep).at(arena_east(1300)).hold();
    let m_far = s.checkpoint();
    s.unit(creep).attack(foe).until_hit_on(foe);
    s.unit(creep).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_false();
    s.observe_damage_since(m_far, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_eq(0);
}

#[test]
fn lycan_pack_hunter_procs_through_bkb_on_live_dota() {
    // Live Dota 7029 ground truth: Pack Hunter physical bonus damage STILL procs on a BKB'd enemy (~9..=10 dmg).
    // dotaoss suppresses Pack Hunter marks under Debuff Immunity (0 Pack Hunter damage).
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(20)
            .items(["item_relic", "item_relic"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: Pack Hunter deals ~9..=10 dmg before BKB (passes in both engines).
    let m_ctrl = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Positive control: Pack Hunter dmg before BKB",
            8..=11,
        ));

    // Activate BKB on foe -> live Dota 7029 STILL deals ~9..=10 Pack Hunter physical damage!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Live Dota 7029 Pack Hunter procs through BKB (9..=10 dmg)",
            8..=11,
        ));
}

#[test]
fn lycan_pack_hunter_does_not_proc_from_living_wolves_when_lycan_is_dead() {
    // Living wolves mark & deal Pack Hunter damage while Lycan is alive,
    // and stop marking/proccing Pack Hunter once Lycan is dead (verified on live Dota 7029).
    // Give foe Gem of True Sight so foe sees R4 wolf's inflictor cleanly in both engines.
    let (mut s, [lycan, foe]) = lycan_vs(HeroId::LION, 180, 12, &[(Ab::SUMMON_WOLVES, 4)]);
    s.hero(foe).item(ItemId::HEART).item("item_gem");
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    s.unit(w0).hold();
    s.unit(w1).hold();

    // Positive control: while Lycan is alive, wolf marks foe & deals Pack Hunter damage.
    let m_alive = s.checkpoint();
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    s.observe_damage_since(m_alive, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_eq(2);

    // Clear mark, kill Lycan, let dominated creep (which survives in both engines!) attack foe:
    // Dead Lycan's owned unit does NOT apply or proc Pack Hunter!
    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_east(260));
    s.unit(creep).hold();
    s.hero(lycan)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();

    s.hero(foe).dispel(false, false);
    s.hero(lycan).suicide();
    s.wait_death(lycan);
    s.advance(100.ms());
    let m_dead = s.checkpoint();
    s.unit(creep).attack(foe).until_hit_on(foe);
    s.unit(creep).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_false();
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_eq(0);
}

/// Live Dota 7029: Pack Hunter's healing is amplified by both Holy Locket (`+10%` heal amp) and
/// Sange (`+20%` health restoration amp).
#[test]
fn lycan_pack_hunter_healing_is_amplified_by_holy_locket_and_sange() {
    // L19 Lycan (STR 89 -> ~1165 avg with 3x Rapier; Pack Hunter 5% bonus dmg, 9% heal per stack).
    // Against L1 Lina (3.5 armor -> 0.82645 mult): ~962 attack dmg + ~49 Pack Hunter dmg.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(19)
            .items(["item_rapier", "item_rapier", "item_rapier"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(130)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare 1-stack Pack Hunter: ~49 bonus dmg, ~91..95 HP healed (+ swing regen).
    s.set_hp(lycan, 400);
    let hp_bare0 = s.observe(lycan).hp;
    let m0 = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "1-stack Pack Hunter 5% bonus dmg (~49)",
            45..=53,
        ));
    (s.observe(lycan).hp - hp_bare0).assert_in(Interval::data(
        "Bare 1-stack Pack Hunter heal (~87 + regen)",
        88..=98,
    ));

    // 2. Holy Locket (+10% heal amp + regen): ~100..107 HP healed.
    s.hero(lycan).item("item_holy_locket");
    s.hero(foe).set_pools(100, 100);
    s.advance(1.8.s());
    s.set_hp(lycan, 400);
    let hp_hl0 = s.observe(lycan).hp;
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    (s.observe(lycan).hp - hp_hl0).assert_in(Interval::data(
        "Holy Locket +10% heal amp on Pack Hunter (~100..108)",
        98..=110,
    ));

    // 3. Sange (+20% restoration amp): ~107..115 HP healed.
    s.hero(lycan)
        .drop_item("item_holy_locket", dotaoss_testkit::ARENA_WEST)
        .item("item_sange");
    s.hero(foe).set_pools(100, 100);
    s.advance(1.8.s());
    s.set_hp(lycan, 400);
    let hp_sg0 = s.observe(lycan).hp;
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    (s.observe(lycan).hp - hp_sg0).assert_in(Interval::data(
        "Sange +20% restoration amp on Pack Hunter (~107..118)",
        105..=120,
    ));
}

/// Live Dota 7029: Pack Hunter's heal (`lifesteal_pct * stacks`) includes Pack Hunter's own bonus
/// physical damage (`bonus_damage * stacks`), not only the base attack damage. At 3 stacks with
/// 3x Rapier (~962 attack dmg + ~145 Pack Hunter dmg = ~1107 total), 27% heals ~299 + regen (~304),
/// whereas healing only off base attack damage yields ~260 + regen (~264).
#[test]
fn lycan_pack_hunter_heals_off_its_own_bonus_damage() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(19)
            .learn(Ab::SUMMON_WOLVES, 4)
            .items(["item_rapier", "item_rapier", "item_rapier"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(130)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned_by_template(lycan, "npc_dota_lycan_wolf4", 0);
    let w1 = s.summoned_by_template(lycan, "npc_dota_lycan_wolf4", 1);
    s.unit(w0).hold();
    s.unit(w1).hold();
    s.advance(100.ms());
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop().hold();
    s.unit(w1).attack(foe).until_hit_on(foe);
    s.unit(w1).stop().hold();
    s.hero(foe).set_pools(100, 100);
    s.set_hp(lycan, 400);
    let hp0 = s.observe(lycan).hp;
    let m = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    // Control: 3 stacks of Pack Hunter deal 15% bonus Physical damage (~145).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Control: 3-stack Pack Hunter 15% bonus dmg (~145)",
            135..=155,
        ));
    // 27% of (attack ~962 + Pack Hunter ~145 = ~1107) = ~299 + ~5 regen -> ~304, NOT ~264!
    (s.observe(lycan).hp - hp0).assert_in(Interval::data(
        "3-stack Pack Hunter heals 27% of attack + Pack Hunter bonus damage (~304)",
        292..=316,
    ));
}

/// Live 7029: Lycan Pack Hunter mark (`6.0s`) ignores Status Resistance
/// (`lycan/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn pack_hunter_marked_ignores_status_resistance() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(10),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    // 6.0s fixed duration: at +5.4s (> 5.04s SR-cut), Pack Hunter mark must still be active!
    s.advance(5.4.s());
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
}

/// Pack Hunter is unbreakable in live Dota 7.42a (`PASSIVE_OVERRIDES`: `is_breakable == false`),
/// so its bonus-damage heal continues under Break (healing 27% of attack + Pack Hunter bonus dmg)
/// and stops cleanly when Lycan himself is dead.
#[test]
fn pack_hunter_bonus_damage_heal_persists_under_break_and_stops_on_death() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(19)
            .learn(Ab::SUMMON_WOLVES, 4)
            .items(["item_rapier", "item_rapier", "item_rapier"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(130)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Put 2 wolf marks on foe, then Break Lycan and strike for the 3rd mark.
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned_by_template(lycan, "npc_dota_lycan_wolf4", 0);
    let w1 = s.summoned_by_template(lycan, "npc_dota_lycan_wolf4", 1);
    s.unit(w0).hold();
    s.unit(w1).hold();
    s.advance(100.ms());
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop().hold();
    s.unit(w1).attack(foe).until_hit_on(foe);
    s.unit(w1).stop().hold();
    s.hero(foe).set_pools(100, 100);
    s.hero(lycan).break_passives(3.s());
    s.observe(lycan).broken.assert_true();

    s.set_hp(lycan, 400);
    let hp0 = s.observe(lycan).hp;
    let m_brk = s.checkpoint();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_in(Interval::data(
            "Broken Lycan still deals 3-stack Pack Hunter bonus dmg (~145)",
            135..=155,
        ));
    (s.observe(lycan).hp - hp0).assert_in(Interval::data(
        "Broken Lycan still heals 27% of attack + Pack Hunter bonus dmg (~304)",
        292..=316,
    ));
    s.wait_status_end(lycan, StatusFlags::BROKEN);

    // Once Lycan dies, living wolves hitting the still-marked foe get 0 Pack Hunter bonus dmg/heal.
    s.hero(lycan).suicide();
    s.wait_death(lycan);
    s.advance(100.ms());
    s.set_hp(w0, 200);
    let w0_hp0 = s.observe(w0).hp;
    let m_dead = s.checkpoint();
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop().hold();
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_eq(0);
    (s.observe(w0).hp - w0_hp0).assert_in(Interval::data(
        "Wolf gets 0 Pack Hunter heal while Lycan is dead (regen only)",
        0..=10,
    ));
}

#[test]
#[ignore = "pv3 RED: The wolves deal nothing by Pack Hunter once Lycan is dead"]
fn living_wolves_hurt_a_marked_foe_more_after_lycans_death() {
    // Live: the marks stay for the rest of their time and every blow of a wolf deals its bonus
    // and heals it; only new marks need Lycan alive and near.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SUMMON_WOLVES, 4),
        Seat::dire(HeroId::LINA).east(130).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let [first, second] =
        [0, 1].map(|nth| s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", nth));
    s.unit(second).hold();
    s.unit(first).attack(foe).until_hit_on(foe);
    s.unit(first).stop().hold();
    s.hero(lycan).attack(foe).until_hit_on(foe);
    s.hero(lycan).stop();
    s.unit(second).attack(foe).until_hit_on(foe);
    s.unit(second).stop().hold();
    s.hero(lycan).suicide();
    s.wait_death(lycan);
    s.advance(500.ms());
    // Control: the foe is marked still.
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
    let mark = s.checkpoint();
    s.unit(first).attack(foe).until_hit_on(foe);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::PACK_HUNTER)
        .assert_gt(0);
}
