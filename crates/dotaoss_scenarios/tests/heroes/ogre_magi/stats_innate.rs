//! Ogre Magi base stats (every level 1..=30) and Dumb Luck innate (0 INT, INT items give 0 mana,
//! STR items give +6/STR, L10L +3 mana/STR & +0.01 mana regen/STR, L15R +80 damage, L20R +25 STR,
//! Break interaction, Manta illusion, and hidden innate wire level 1 at spawn).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use dotaoss_scenarios::helpers::fx;

#[test]
fn ogre_magi_base_stats_every_level_1_to_30_dumb_luck_items_talents_and_break() {
    let (mut s, [ogre, _]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1 stats: STR 26, AGI 14, INT 0, MS 295, HP 720, Mana 276 (120 + 26*6), avg dmg 74.
    s.observe(ogre).move_speed.assert_eq(fx(295));

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(ogre).level(lvl);
            s.advance(100.ms());
        }
        let str_v = 26 + 4 * i32::from(lvl - 1);
        let agi_f = 14.0_f64 + 1.5_f64 * f64::from(lvl - 1);
        let exp_hp = 200 + str_v * 20;
        let exp_mana = 120 + str_v * 6;
        let exp_dmg = 48 + str_v;
        let arm_raw = (((4.0_f64 + agi_f / 6.0) * 65536.0).round()) as i32;
        s.observe(ogre).max_hp.assert_eq(exp_hp);
        s.observe(ogre).max_mana.assert_eq(exp_mana);
        s.observe(ogre).attack_damage.assert_eq(exp_dmg);
        s.observe(ogre).armor.assert_in(Interval::data(
            "Ogre Magi armor 4 + agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }

    // At L30 (STR=142, max_hp=3040, max_mana=972, avg_dmg=190):
    // 1. INT item (Staff of Wizardry +10 INT) gives 0 max_mana under Dumb Luck.
    s.hero(ogre).item(ItemId::STAFF_OF_WIZARDRY);
    s.advance(100.ms());
    s.observe(ogre).max_mana.assert_eq(972);

    // 2. STR item (Ogre Axe +10 STR -> STR=152) adds +200 HP (3240) and +60 max_mana (1032).
    s.hero(ogre).item(ItemId::OGRE_AXE);
    s.advance(100.ms());
    s.observe(ogre).max_hp.assert_eq(3240);
    s.observe(ogre).max_mana.assert_eq(1032);

    // 3. L10L (+3 mana/STR -> 9/STR): 120 + 152*9 = 1488 max_mana!
    s.hero(ogre).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(ogre).max_mana.assert_eq(1488);

    // 4. L15R (+80 attack damage: 200 -> 280) + L20R (+25 STR -> STR=177: HP 3740, mana 120+177*9=1713, dmg 305).
    s.hero(ogre)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    s.observe(ogre).max_hp.assert_eq(3740);
    s.observe(ogre).max_mana.assert_eq(1713);
    s.observe(ogre).attack_damage.assert_eq(305);

    // 5. Break does NOT disable Dumb Luck (not breakable in 7.42a).
    s.apply_silver_edge_break(ogre);
    s.observe(ogre).broken.assert_true();
    s.observe(ogre).max_mana.assert_eq(1713);

    // 6. Manta illusion inherits Dumb Luck mana (STR=187 -> 120+187*9 = 1803).
    s.hero(ogre)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(200.ms());
    let illu = s.illusion(ogre, 0);
    s.observe(illu).max_mana.assert_eq(1803);
}

#[test]
fn ogre_magi_manta_illusion_excludes_l15r_green_bonus_damage() {
    let (mut s, [ogre, cm]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(15)
            .talent(TalentSlot::of::<3>()) // L15R: +80 green attack damage
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(900)
            .level(1)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L15 Ogre + Manta STR=92 -> white avg=140, with L15R +80 green -> 220 total.
    s.observe(ogre).attack_damage.assert_eq(220);
    s.hero(ogre).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(ogre, 0);
    let illu1 = s.illusion(ogre, 1);
    // 110u north of Crystal Maiden: clear of Manta's random spread around Ogre, inside melee range.
    s.unit(illu0)
        .at(dotaoss_testkit::arena_offset(180, 110))
        .hold();
    s.unit(illu1).at(dotaoss_testkit::arena_east(-400)).hold();
    s.hero(cm).at(dotaoss_testkit::arena_east(180)).hold();

    // Illusion inherits Dumb Luck mana (120 + 92*6 = 672) and deals 33% of WHITE base damage
    // (140 * 0.33 * 0.862 vs L1 CM 2.67 armor = 40; excludes L15R +80 green damage which would be ~63).
    s.observe(illu0).max_mana.assert_eq(672);
    let m = s.checkpoint();
    s.unit(illu0).attack(cm).until_hit_on(cm);
    s.unit(illu0).stop();
    s.observe_damage_since(m, cm)
        .total()
        .assert_in(Interval::data(
            "Manta illusion deals 33% of 140 white dmg (~40), not 220 (~63)",
            37..=44,
        ));
}

#[test]
#[ignore = "pv3 RED: hidden innate ogre_magi_dumb_luck reports wire ability_level=0 in dotaoss vs live 7029 ability_level=1"]
fn ogre_magi_dumb_luck_innate_level_1_at_spawn() {
    let (s, [ogre, _]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control: L1 Ogre Magi max_mana = 276 (Dumb Luck active).
    s.observe(ogre).max_mana.assert_eq(276);
    s.observe(ogre).ability(Ab::DUMB_LUCK).level.assert_eq(1);
}
