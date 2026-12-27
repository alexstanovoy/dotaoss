//! Bloodlust (E) and Fire Shield (Shard F) tests for Ogre Magi:
//! - Bloodlust: ranks 1..=4 MS (+6/8/10/12%), self vs ally attack speed cadence (+100/+135 with L15L),
//!   BKB ally, basic dispel, friendly-only, rejects invuln Cycloned ally.
//! - Fire Shield: 3 charges (Finger of Death & lane creep spend 0; 3 hero attacks spend 3 -> expires),
//!   85% attack absorb, 160 Magical retaliation (`by_ability`), Sniper Take Aim Headshot = 1 charge,
//!   BKB attacker retaliation (40% reduced Magical), basic dispel, and friendly-only.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn bloodlust_ranks_1_to_4_ms_as_cadence_l15l_bkb_dispel_and_invuln() {
    let (mut s, [ogre, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(15)
            .item(ItemId::CYCLONE)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L15 Sven + Eul's Cyclone (+20 flat MS) has 345 base MS:
    // +6/8/10/12% -> 365.7 / 372.6 / 379.5 / 386.4!
    // L15 Ogre STR = 82 -> max_mana = 120 + 82*6 = 612.
    for (mana, cd_secs, ms_tenths) in [
        (40, 20u64, 3657),
        (50, 18, 3726),
        (60, 16, 3795),
        (70, 14, 3864),
    ] {
        s.hero(ogre)
            .learn(Ab::BLOODLUST, 1)
            .refresh_hero(true, true);
        s.hero(ogre)
            .cast_on(Ab::BLOODLUST, ally)
            .until_effect(ally, Ef::BLOODLUST);
        s.observe(ogre).mana.assert_in(Interval::data(
            "612 max_mana - Bloodlust mana (+ up to 0.3s regen)",
            (612 - mana)..=(612 - mana + 2),
        ));
        s.observe(ogre)
            .ability(Ab::BLOODLUST)
            .cooldown
            .assert_in(Interval::data(
                "Bloodlust rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe(ally).move_speed.assert_in(Interval::data(
            "Bloodlust ally MS (345 * (1 + pct))",
            dotaoss_proto::Fixed::from_ratio(ms_tenths - 2, 10)
                ..=dotaoss_proto::Fixed::from_ratio(ms_tenths + 2, 10),
        ));
        s.dispel(ally, false, true);
        s.observe(ally).has_effect(Ef::BLOODLUST).assert_false();
    }

    // L15L (+20 ally / +35 self AS) + BKB ally still receives Bloodlust!
    s.hero(ogre)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ally)
        .until_effect(ally, Ef::BLOODLUST);
    s.observe(ally).move_speed.assert_in(Interval::data(
        "R4 Bloodlust Sven+Cyclone MS = 386.4",
        dotaoss_proto::Fixed::from_ratio(3862, 10)..=dotaoss_proto::Fixed::from_ratio(3866, 10),
    ));

    let m_ally = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.advance(2.55.s());
    s.hero(ally).stop();
    s.observe_damage_since(m_ally, foe)
        .total()
        .assert_in(Interval::data(
            "L15L Bloodlust BKB Sven lands 4 hits in 2.55s (~433)",
            395..=470,
        ));

    // Self-cast R4 + L15L (+135 AS on Ogre): place Ogre clear of Sven at (280, 100).
    s.hero(ogre)
        .at(arena_offset(280, 100))
        .hold()
        .refresh_hero(true, true);
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ogre)
        .until_effect(ogre, Ef::BLOODLUST);
    s.observe(ogre)
        .move_speed
        .assert_in(Interval::data("Ogre +12% MS = 330.4", fx(330)..=fx(331)));
    let m_self = s.checkpoint();
    s.hero(ogre).attack(foe).until_hit_on(foe);
    s.advance(2.75.s());
    s.hero(ogre).stop();
    s.observe_damage_since(m_self, foe)
        .total()
        .assert_in(Interval::data(
            "L15L Bloodlust self Ogre lands 5 hits in 2.75s (~410)",
            365..=470,
        ));

    // Bloodlust rejects invulnerable Cycloned ally.
    s.advance(4.0.s());
    s.dispel(ally, false, true);
    s.hero(ally)
        .use_item_on(ItemId::CYCLONE, ally)
        .until_effect(ally, Ef::CYCLONE);
    s.hero(ogre).refresh_hero(true, true);
    s.hero(ogre)
        .try_cast_on(Ab::BLOODLUST, ally)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(ally).has_effect(Ef::BLOODLUST).assert_false();
    s.wait_effect_end(ally, Ef::CYCLONE);

    // Friendly-only: cannot cast on enemy hero (put hard check last!).
    s.hero(ogre)
        .try_cast_on(Ab::BLOODLUST, foe)
        .expect_any_rejected();
}

#[test]
fn fire_shield_shard_charges_absorb_retaliation_creeps_spells_headshot_and_dispel() {
    let (mut s, [ogre, sniper, lion]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(12).shard().passive(),
        Seat::dire(HeroId::SNIPER)
            .east(300)
            .level(12)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(12)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    // Cast Fire Shield on self: 3 charges, 15s CD, 50 mana.
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    s.observe(ogre)
        .ability(Ab::FIRE_SHIELD)
        .cooldown
        .assert_in(Interval::data("Fire Shield 15s CD", 14.5.s()..=15.0.s()));

    // 1. Spell damage (R1 Finger of Death = 570 Magical -> 428 on 0-INT Ogre) spends 0 charges.
    let m_fod = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, ogre)
        .until_hit_on(ogre);
    s.observe_damage_since(m_fod, ogre)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(428);
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 2. Enemy lane creep attack spends 0 charges.
    let creep = s.spawn_demo_melee_creep(ogre, Team::Dire, arena_east(80));
    s.unit(creep).attack(ogre).until_hit_on(ogre);
    s.hero(ogre).destroy(creep);
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 3. Plain hero attack (Lion right-click): spends charge 3 -> 2, absorbs 85% (< 15 dmg taken),
    //    and fires 160 Magical retaliation fireball (`by_ability(Ab::FIRE_SHIELD)`).
    let m_lion_atk = s.checkpoint();
    s.hero(lion).attack(ogre).until_hit_on(ogre);
    s.hero(lion).stop();
    s.advance(750.ms());
    s.observe_damage_since(m_lion_atk, ogre)
        .total()
        .assert_in(Interval::data(
            "85%-absorbed plain Lion attack (< 16)",
            3..=16,
        ));
    s.observe_damage_since(m_lion_atk, lion)
        .by_ability(Ab::FIRE_SHIELD)
        .assert_in(Interval::data(
            "Fire Shield 160 Magical retaliation on Lion (~110)",
            102..=118,
        ));
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 4. Sniper Take Aim guaranteed Headshot spends ONLY 1 charge (2 -> 1 -> shield still active!),
    //    and fires 160 Magical retaliation at Sniper (~112).
    s.hero(sniper).cast(Ab::TAKE_AIM).until_cast();
    let m_hs = s.checkpoint();
    s.hero(sniper).attack(ogre).until_hit_on(ogre);
    s.hero(sniper).stop();
    s.advance(650.ms());
    s.observe_damage_since(m_hs, sniper)
        .by_ability(Ab::FIRE_SHIELD)
        .assert_in(Interval::data(
            "Fire Shield 160 Magical retaliation on Sniper (~112)",
            105..=120,
        ));
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 5. Attack #3 spends final charge (1 -> 0 -> shield expires!).
    s.hero(lion).attack(ogre).until_hit_on(ogre);
    s.hero(lion).stop();
    s.advance(200.ms());
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_false();

    // 6. Fresh Fire Shield is basic-dispellable.
    s.hero(ogre).refresh_hero(true, true);
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    s.dispel(ogre, false, true);
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_false();
}

#[test]
fn fire_shield_retaliation_reduced_by_bkb_and_rejects_enemy_target() {
    let (mut s, [ogre, sniper]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(12).shard().passive(),
        Seat::dire(HeroId::SNIPER)
            .east(300)
            .level(12)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);

    // 1. Non-BKB Sniper takes full 160 * 0.70 = 112 Magical retaliation.
    let m_ctrl = s.checkpoint();
    s.hero(sniper).attack(ogre).until_hit_on(ogre);
    s.hero(sniper).stop();
    s.advance(650.ms());
    s.observe_damage_since(m_ctrl, sniper)
        .by_ability(Ab::FIRE_SHIELD)
        .assert_in(Interval::data(
            "Non-BKB Sniper takes 112 retaliation",
            107..=117,
        ));

    // 2. BKB Sniper takes 40% reduced Magical retaliation (160 * 0.70 * 0.40 = 45).
    s.hero(sniper).use_item("item_black_king_bar").until_cast();
    s.observe(sniper).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(sniper).attack(ogre).until_hit_on(ogre);
    s.hero(sniper).stop();
    s.advance(650.ms());
    s.observe_damage_since(m_bkb, sniper)
        .by_ability(Ab::FIRE_SHIELD)
        .assert_in(Interval::data("BKB Sniper takes 45 retaliation", 42..=48));

    // 3. Friendly-only: cannot cast Fire Shield on enemy (hard check last!).
    s.hero(ogre).refresh_hero(true, true);
    s.hero(ogre)
        .try_cast_on(Ab::FIRE_SHIELD, sniper)
        .expect_any_rejected();
}
