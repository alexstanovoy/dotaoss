//! Sven base stats (every level 1..=30), Wrath of God innate (hidden innate wire level, level
//! scaling `floor(STR * (15 + lvl) / 100)`, Break does NOT disable Wrath of God, Manta illusion
//! excludes Wrath of God green damage).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn sven_base_stats_and_wrath_of_god_every_level_1_to_30() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1: STR 24 (+3.5), AGI 18 (+2.2), INT 16 (+1.5), MS 325, armor 0 + agi/6,
    // base dmg 37..39 (avg 38) + STR + Wrath of God `floor(STR * (15 + lvl) / 100)`.
    s.observe(sven).move_speed.assert_eq(fx(325));

    let mut agi_f32: f32 = 18.0;
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(sven).level(lvl);
            s.advance(100.ms());
            agi_f32 += 2.2_f32;
        }
        let d = i32::from(lvl - 1);
        let str_i = 24 + (35 * d) / 10;
        let int_i = 16 + (15 * d) / 10;
        let wrath = (str_i * (15 + i32::from(lvl))) / 100;
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_i * 12;
        let exp_dmg = 38 + str_i + wrath;
        let arm_raw = (((f64::from(agi_f32) / 6.0) * 65536.0).round()) as i32;
        s.observe(sven).max_hp.assert_eq(exp_hp);
        s.observe(sven).max_mana.assert_eq(exp_mana);
        s.observe(sven).attack_damage.assert_in(Interval::data(
            "Sven avg dmg 38 + STR + Wrath of God (±1 rounding)",
            (exp_dmg - 1)..=(exp_dmg + 1),
        ));
        s.observe(sven).armor.assert_in(Interval::data(
            "Sven armor agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }
}

#[test]
fn sven_wrath_of_god_innate_level_1_at_spawn() {
    let (s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(1).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control: Wrath of God damage active at L1 (38 + 24 + floor(24*0.16)=3 = 65) in both engines.
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L1 Sven avg damage with Wrath of God (65)",
        65..=65,
    ));
    // Hidden innate wire level is 1 on live Dota 7029 (dotaoss reports 0).
    s.observe(sven).ability(Ab::WRATH_OF_GOD).level.assert_eq(1);
}

#[test]
fn sven_wrath_of_god_not_breakable_by_silver_edge() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(30).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control: unbroken L30 Sven avg damage is 219 (38 + 125 STR + 56 Wrath) in both engines.
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "Unbroken L30 Sven avg damage (219)",
        218..=220,
    ));

    // Under Silver Edge Break, live Dota 7029 keeps Wrath of God (act=219).
    s.apply_silver_edge_break(sven);
    s.observe(sven).broken.assert_true();
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "Broken L30 Sven keeps Wrath of God on live 7029 (219)",
        218..=220,
    ));
}

#[test]
fn sven_wrath_of_god_manta_illusion_excludes_wrath_damage() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(25)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(950)
            .level(1)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Control: L25 Sven + Manta (+10 STR -> STR=118): white = 38+118 = 156, Wrath = 47 -> 203 in both.
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L25 Sven + Manta avg damage (203)",
        202..=204,
    ));

    // Manta melee illusion deals 33% of white damage ONLY (no Wrath of God green damage):
    // L1 CM armor = 2.5 (0.87x) -> 156 * 0.33 * 0.87 = ~45. The second image must not strike on its own.
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(sven, 0);
    let illu1 = s.illusion(sven, 1);
    s.unit(illu0).hold();
    s.unit(illu1).hold();
    s.hero(foe).at(arena_east(220)).hold();
    // It shows the number of its hero all the same, so nothing gives it away.
    s.observe(illu0).attack_damage.assert_in(Interval::data(
        "L25 Sven Manta illusion shown damage (203)",
        202..=204,
    ));
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(illu0).attack(foe).until_hit_on(foe);
    s.unit(illu0).stop();
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "L25 Sven Manta illusion combat hit vs L1 CM (33% white, no Wrath -> ~45)",
            40..=50,
        ));
}

#[test]
#[ignore = "pv3 RED: Break takes the damage of Wrath of God (patch 7.41, 163; live 219, a Dota bug; dotaoss 219)"]
fn wrath_of_god_gives_no_damage_under_break() {
    // Both are wrong: the data says `IsBreakable` 1, and live, like dotaoss, keeps the damage.
    // 38 and 125 of strength are left of 219 at level 30.
    let (mut s, [sven, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(30),
        Seat::dire(HeroId::PUDGE).east(1000),
    ])
    .passive()
    .build();
    s.observe(sven)
        .attack_damage
        .assert_in(Interval::data("whole", 218..=220));
    s.break_passives(sven, 3.s());
    s.advance(100.ms());
    s.observe(sven).broken.assert_true();
    s.observe(sven)
        .attack_damage
        .assert_in(Interval::data("without Wrath of God", 162..=164));
}
