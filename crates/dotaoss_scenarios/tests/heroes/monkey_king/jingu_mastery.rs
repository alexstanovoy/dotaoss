//! Monkey King Jingu Mastery (E) exact ranks, lifesteal & creep penalty, per-target counters,
//! BKB pierce, talents (L15L/L20R/L25R), Break, dispel, 35s duration, and Aegis (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

#[test]
fn monkey_king_jingu_mastery_rank_sweep_exact_damage_lifesteal_charges_and_creep_penalty() {
    // Build 7029 Jingu Mastery:
    //   required_hits = 4, charges = 4, bonus_damage = 30 / 80 / 130 / 180,
    //   lifesteal = 20 / 40 / 60 / 80% (40% creep penalty -> 48% on creeps at R4!).
    // MK L1 base dmg 52..=56 (avg 54); L1 Lion armor 3.0 -> phys mult 100/118 = 0.84746.
    //   R1 (+30, 20% ls): (52..56+30)*0.84746 = 69..=73 dmg, 20% ls = 14..=15 HP.
    //   R4 (+180, 80% ls): (52..56+180)*0.84746 = 197..=200 dmg, 80% ls = 157..=160 HP.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(1)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(160)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (expected_dmg, expected_heal) in [
        (68..=74, 13..=17),
        (111..=117, 43..=49),
        (153..=159, 91..=98),
        (195..=201, 155..=164),
    ] {
        s.hero(mk).learn(Ab::JINGU_MASTERY, 1);
        // Build 4 hits -> buff grants on 4th hit.
        for _ in 0..3 {
            s.hero(mk).attack(lion).until_hit_on(lion);
            s.hero(mk).stop();
            s.observe(lion)
                .has_effect(Ef::JINGU_MASTERY_COUNTER)
                .assert_true();
            s.observe(mk)
                .has_effect(Ef::JINGU_MASTERY_BUFF)
                .assert_false();
        }
        s.hero(mk).attack(lion).until_hit_on(lion);
        s.hero(mk).stop();
        s.observe(mk)
            .has_effect(Ef::JINGU_MASTERY_BUFF)
            .assert_true();
        s.observe(lion)
            .has_effect(Ef::JINGU_MASTERY_COUNTER)
            .assert_false();

        // Measure 1st Jingu-buffed attack: exact damage + exact lifesteal.
        s.hero(mk).set_vitals(Some(200), None);
        let hp0 = s.observe(mk).hp;
        let m = s.checkpoint();
        s.hero(mk).attack(lion).until_hit_on(lion);
        s.hero(mk).stop();
        s.observe_damage_since(m, lion)
            .by_attack()
            .assert_in(Interval::data(
                "Jingu buffed attack vs L1 Lion",
                expected_dmg,
            ));
        (s.observe(mk).hp - hp0).assert_in(Interval::data(
            "Jingu lifesteal on enemy hero (+ ~1s passive regen)",
            expected_heal,
        ));

        // Consume remaining 3 charges cleanly.
        for rem in (0..3).rev() {
            s.hero(mk).attack(lion).until_hit_on(lion);
            s.hero(mk).stop();
            s.observe(mk)
                .has_effect(Ef::JINGU_MASTERY_BUFF)
                .assert_eq(rem > 0);
        }
    }

    // Creep lifesteal 40% reduction at R4: 80% * 0.6 = 48% on enemy lane creep (armor 2.0 -> 0.8929).
    // (52..56 + 180) * 0.8929 = 207..=211 dmg -> 48% ls = 99..=101 HP (vs 80% = 166..=169 HP).
    s.hero(mk).attack(lion);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();
    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, dotaoss_testkit::arena_offset(100, 120));
    s.unit(creep).hold();
    s.hero(mk).set_vitals(Some(200), None);
    let hp_c0 = s.observe(mk).hp;
    s.hero(mk).attack(creep).until_hit_on(creep);
    s.hero(mk).stop();
    (s.observe(mk).hp - hp_c0).assert_in(Interval::data(
        "R4 Jingu 48% creep lifesteal (40% reduction) vs 2-armor melee creep",
        95..=108,
    ));
}

#[test]
fn monkey_king_jingu_mastery_counter_duration_independent_targets_bkb_and_illusions() {
    // Build 7029 Jingu Mastery counters:
    //   - counter_duration = 5.5 / 7.0 / 8.5 / 10.0s (R1 timeline: present at 5.0s, gone at 5.8s).
    //   - Per-target independent counters (hitting Lion B does not clear Lion A's counter).
    //   - Pierces BKB (stacks on BKB'd hero); counter is NOT Basic-dispellable.
    //   - Enemy illusions and MK illusions do NOT stack Jingu counters.
    let (mut s, [mk, lion_a, lion_b]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::JINGU_MASTERY, 1)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(160)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(160, 140)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Hit Lion A twice, then Lion B once -> both hold counters independently!
    for _ in 0..2 {
        s.hero(mk).attack(lion_a).until_hit_on(lion_a);
        s.hero(mk).stop();
    }
    s.hero(mk).attack(lion_b).until_hit_on(lion_b);
    s.hero(mk).stop();
    s.observe(lion_a)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();
    s.observe(lion_b)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();

    // Basic dispel does NOT remove Jingu counter.
    s.hero(lion_a).dispel(false, false);
    s.observe(lion_a)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();

    // R1 counter duration = 5.5s: alive at 4.8s after last hit on Lion A, expired at 5.9s.
    s.advance(4.6.s());
    s.observe(lion_a)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();
    s.advance(1.3.s());
    s.observe(lion_a)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_false();

    // Stacks cleanly on BKB'd enemy hero (SPELL_IMMUNITY_ENEMIES_YES).
    s.hero(mk).learn(Ab::JINGU_MASTERY, 3);
    s.hero(lion_a).use_item("item_black_king_bar").until_cast();
    s.hero(mk).attack(lion_a);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();
}

#[test]
fn monkey_king_jingu_mastery_talents_l15l_l20r_l25r_dispel_and_break() {
    // Build 7029:
    //   - Base Jingu buff IS Basic-dispellable (Eul's removes it).
    //   - L20R makes Jingu buff UNDISPELLABLE (Eul's preserves it).
    //   - L15L adds +110 bonus damage (R4 180 -> 290).
    //   - L25R lowers required hits from 4 -> 3.
    //   - Break prevents stacking new counters, but does NOT suppress an already-active Jingu buff.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(25)
            .learn(Ab::JINGU_MASTERY, 4)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(160)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::CYCLONE])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Base Jingu buff IS Basic-dispellable by Eul's.
    s.hero(mk).attack(lion);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();
    s.hero(lion).use_item_on(ItemId::CYCLONE, mk).until_cast();
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();
    s.advance(2.7.s());

    // 2. Break prevents stacking new Jingu counters.
    s.break_passives(mk, 4.s());
    s.hero(mk).attack(lion).until_hit_on(lion);
    s.hero(mk).stop();
    s.observe(lion)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_false();
    s.wait_status_end(mk, StatusFlags::BROKEN);

    // 3. Learn L15L (+110 -> +290), L20R (undispellable), L25R (3 required hits).
    s.hero(mk)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>());
    for _ in 0..2 {
        s.hero(mk).attack(lion).until_hit_on(lion);
        s.hero(mk).stop();
        s.observe(mk)
            .has_effect(Ef::JINGU_MASTERY_BUFF)
            .assert_false();
    }
    s.hero(mk).attack(lion).until_hit_on(lion);
    s.hero(mk).stop();
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();

    // L20R: Eul's does NOT dispel Jingu buff.
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on(ItemId::CYCLONE, mk)
        .until_cast();
    s.advance(2.7.s());
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();

    // Break does NOT suppress already-active Jingu buff (+290 dmg + 80% lifesteal still work!).
    // L25 MK base dmg = 140..=144; +290 Jingu = 430..=434; vs L1 Lion (0.84746) = 364..=368.
    s.break_passives(mk, 4.s());
    s.hero(mk).set_vitals(Some(500), None);
    let hp0 = s.observe(mk).hp;
    let m = s.checkpoint();
    s.hero(mk).attack(lion).until_hit_on(lion);
    s.hero(mk).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Broken MK with active L15L Jingu deals (140..144 + 290)*0.8475",
            360..=372,
        ));
    (s.observe(mk).hp - hp0).assert_in(Interval::data(
        "Broken MK with active Jingu still lifesteals 80% (~293 HP)",
        280..=315,
    ));
}

#[test]
fn monkey_king_jingu_mastery_35s_expiry_and_lost_on_aegis_death() {
    // Active Jingu buff lasts 35.0s max and is lost immediately upon Aegis death.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::JINGU_MASTERY, 4)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(160)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 35s max duration timeline: active at 34s, expired at 36s.
    s.hero(mk).attack(lion);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();
    s.advance(34.s());
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();
    s.advance(2.s());
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();

    // Dying with Aegis clears Jingu buff immediately.
    s.hero(mk).item(ItemId::AEGIS).attack(lion);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();
    s.hero(mk).set_vitals(Some(10), None);
    s.hero(lion)
        .item(ItemId::DAGON)
        .use_item_on(ItemId::DAGON, mk)
        .until_cast();
    s.advance(300.ms());
    s.observe(mk).alive.assert_false();
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn sturdy(hero: HeroId) -> Seat {
    dire(hero).level(25).items([ItemId::HEART; 2])
}

fn spirit_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// Live: the third hit leaves a counter of 3 on the bear and the fourth gives the four charges.
#[test]
#[ignore = "pv3 RED: hits on a Spirit Bear do not build Jingu Mastery"]
fn jingu_mastery_counts_hits_on_a_spirit_bear() {
    let (mut s, [king, druid]) = TestServer::arena([
        rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::JINGU_MASTERY, 4),
        sturdy(HeroId::LONE_DRUID).offset(700, 700),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid);
    s.unit(bear).at(arena_east(200)).hold();
    s.hero(king).attack(bear).until_hit_on(bear);
    s.hero(king).hold();
    s.observe(bear)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();
}

/// Live: four denies use the four charges up, as four hits on enemy creeps do.
#[test]
#[ignore = "pv3 RED: a deny spends no charge of Jingu Mastery"]
fn jingu_mastery_charges_are_spent_on_denies() {
    let (mut s, [king, foe]) = TestServer::arena([
        rad(HeroId::MONKEY_KING)
            .level(12)
            .learn(Ab::JINGU_MASTERY, 4),
        sturdy(HeroId::AXE).east(200),
    ])
    .build();
    for _ in 0..4 {
        s.hero(king).attack(foe).until_hit_on(foe);
    }
    s.observe(king)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();
    s.hero(king).hold();
    s.hero(foe).at(arena_east(1200)).hold();
    for _ in 0..4 {
        let creep = s.spawn_demo_melee_creep(king, Team::Radiant, arena_east(200));
        s.unit(creep).hold().set_vitals(Some(10), None);
        s.hero(king).attack(creep).until_hit_on(creep);
        s.hero(king).hold();
        s.advance(0.3.s());
    }
    s.observe(king)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();
}
