//! Enchantress base stats, per-level growth, and Rabble-Rouser innate (build 7029).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{ench_passive_vs, fx};

#[test]
fn enchantress_base_stats_level_1_and_per_level_growth() {
    // Build 7029: INT primary, STR 17 (+2.0), AGI 19 (+2.1), INT 22 (+4.0), base armor 1.0,
    // damage 21..=31 (+22 INT -> avg 48), MS 320, HP 200 + 340 = 540, Mana 75 + 264 = 339.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(e).max_hp.assert_eq(540);
    s.observe(e).max_mana.assert_eq(339);
    s.observe(e).move_speed.assert_eq(fx(320));
    s.observe(e).attack_damage.assert_eq(48);
    s.observe(e)
        .armor
        .assert_ratio(25, 6, "L1 Enchantress armor 1 + 19/6");

    // Level 2 (+2 STR -> +40 HP = 580; +4 INT -> +48 mana = 387, +4 dmg = 52).
    s.hero(e).level(2);
    s.observe(e).max_hp.assert_eq(580);
    s.observe(e).max_mana.assert_eq(387);
    s.observe(e).attack_damage.assert_eq(52);
}

#[test]
fn enchantress_exact_integer_agi_growth_at_l11_and_l21() {
    // 19 + 10*2.1 = 40.0 AGI at L11 -> armor 1 + 40/6 = 46/6 = 7.66667. 19 + 20*2.1 = 61.0 AGI at
    // L21 -> armor 1 + 61/6 = 67/6 = 11.16667.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(e)
        .armor
        .assert_ratio(25, 6, "L1 Enchantress armor control");
    s.observe(e).attack_damage.assert_eq(48);

    s.hero(e).level(11);
    s.observe(e).max_hp.assert_eq(940);
    s.observe(e).max_mana.assert_eq(819);
    s.observe(e).attack_damage.assert_eq(88);
    s.observe(e)
        .armor
        .assert_ratio(46, 6, "L11 Enchantress armor 1 + 40/6");

    s.hero(e).level(21);
    s.observe(e).max_hp.assert_eq(1340);
    s.observe(e).max_mana.assert_eq(1299);
    s.observe(e).attack_damage.assert_eq(128);
    s.observe(e)
        .armor
        .assert_ratio(67, 6, "L21 Enchantress armor 1 + 61/6");
}

#[test]
fn enchantress_rabblerouser_innate_reports_level_1_at_spawn() {
    // Control: unlearned Impetus reports level 0; innate Rabble-Rouser reports level 1 on live Dota 7029.
    let (s, [e, _]) = ench_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(e).ability(Ab::IMPETUS).level.assert_eq(0);
    s.observe(e).ability(Ab::RABBLEROUSER).level.assert_eq(1);
}

#[test]
fn enchantress_rabblerouser_scales_with_level_on_enchanted_neutral_and_break() {
    // Rabble-Rouser: +4% * hero_level damage amp for Enchantress's controlled units vs enemy heroes.
    // L10 Lion: base armor 0, AGI = 18 + 9*1.7 = 33.3 -> armor 5.55 -> phys mult 0.75019.
    // R3-Enchanted Satyr Hellcaller (49..=55 + 40 = 89..=95 dmg):
    //   Broken (+0%): 89..=95 * 0.7502 = 67..=72
    //   L10 (+40%):   89..=95 * 1.40 * 0.7502 = 93..=100
    //   L25 (+100%):  89..=95 * 2.00 * 0.7502 = 133..=143
    let (mut s, [e, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::ENCHANT, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let satyr = s.spawn_demo_neutral_at(e, NeutralKind::SatyrHellcaller, arena_east(250));
    s.unit(satyr).hold();
    s.hero(e).cast_on(Ab::ENCHANT, satyr).until_cast();
    s.unit(satyr).hold();

    let m10 = s.checkpoint();
    s.unit(satyr).attack(foe).until_hit_on(foe);
    s.unit(satyr).stop();
    s.observe_damage_since(m10, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L10 Rabble-Rouser (+40%) R3-Enchanted Satyr Hellcaller (89..=95) vs L10 Lion (5.55 armor)",
            93..=100,
        ));

    s.hero(e).level(25);
    let m25 = s.checkpoint();
    s.unit(satyr).attack(foe).until_hit_on(foe);
    s.unit(satyr).stop();
    s.observe_damage_since(m25, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L25 Rabble-Rouser (+100%) R3-Enchanted Satyr Hellcaller vs L10 Lion",
            133..=143,
        ));

    s.hero(e).break_passives(5.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.unit(satyr).attack(foe).until_hit_on(foe);
    s.unit(satyr).stop();
    s.observe_damage_since(m_brk, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Broken Rabble-Rouser (+0%) R3-Enchanted Satyr Hellcaller vs L10 Lion",
            66..=72,
        ));
}

#[test]
fn enchantress_rabblerouser_persists_while_enchantress_is_dead() {
    // Control: while L25 Enchantress is alive, R3-Enchanted Satyr Hellcaller deals 133..=143 to L10 Lion.
    // After Enchantress dies: live Dota 7029 still deals 133..=143 (+100% Rabble-Rouser);
    // DotaOSS drops Rabble-Rouser when `!self.alive(hero)` and deals only 66..=72.
    let (mut s, [e, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(25)
            .skills(&[(Ab::ENCHANT, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let satyr = s.spawn_demo_neutral_at(e, NeutralKind::SatyrHellcaller, arena_east(250));
    s.unit(satyr).hold();
    s.hero(e).cast_on(Ab::ENCHANT, satyr).until_cast();
    s.unit(satyr).hold();

    // Control while alive: +100% amp = 133..=143.
    let m_alive = s.checkpoint();
    s.unit(satyr).attack(foe).until_hit_on(foe);
    s.unit(satyr).stop();
    s.observe_damage_since(m_alive, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Alive L25 Enchantress Rabble-Rouser control (+100%)",
            133..=143,
        ));

    // Kill Enchantress: live Dota 7029 keeps +100% Rabble-Rouser on Enchanted neutral (133..=143).
    s.hero(e).suicide();
    s.wait_death(e);
    let m_dead = s.checkpoint();
    s.unit(satyr).attack(foe).until_hit_on(foe);
    s.unit(satyr).stop();
    s.observe_damage_since(m_dead, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Dead L25 Enchantress keeps Rabble-Rouser (+100%) on Enchanted Satyr Hellcaller",
            133..=143,
        ));
}

#[test]
fn enchantress_rabblerouser_excludes_enemy_dominated_and_non_hero_targets() {
    let (mut s, [e, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(25)
            .skills(&[(Ab::ENCHANT, 3)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(350)
            .level(6)
            .items([ItemId::HELM_OF_THE_DOMINATOR])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Enemy-dominated neutral (HotD +25 dmg -> 74..=80) hitting L25 Enchantress (armor 12.567,
    //    mult 0.5701): 74..=80 * 0.5701 = 42..=46 (NOT doubled).
    let enemy_neu = s.spawn_demo_neutral_at(e, NeutralKind::SatyrHellcaller, arena_east(120));
    s.unit(enemy_neu).hold();
    s.hero(sd)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, enemy_neu)
        .until_cast();
    s.unit(enemy_neu).hold();
    let m1 = s.checkpoint();
    s.unit(enemy_neu).attack(e).until_hit_on(e);
    s.unit(enemy_neu).stop();
    s.observe_damage_since(m1, e)
        .by_attack()
        .assert_in(Interval::data(
            "Enemy HotD Satyr Hellcaller (74..=80) hitting L25 Enchantress gets NO Rabble-Rouser amp",
            42..=46,
        ));

    // 2. Own R3-Enchanted Satyr Hellcaller (89..=95) hitting Dire melee creep (armor 2, mult 0.8929):
    //    89..=95 * 0.8929 = 79..=85 (NOT doubled).
    let my_neu = s.spawn_demo_neutral_at(e, NeutralKind::SatyrHellcaller, arena_east(-150));
    s.unit(my_neu).hold();
    s.hero(e).cast_on(Ab::ENCHANT, my_neu).until_cast();
    s.unit(my_neu).hold();
    let creep = s.spawn_demo_melee_creep(e, Team::Dire, arena_east(-250));
    s.unit(creep).hold();
    let m2 = s.checkpoint();
    s.unit(my_neu).attack(creep).until_hit_on(creep);
    s.unit(my_neu).stop();
    s.observe_damage_since(m2, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Own Enchanted neutral vs enemy creep gets NO Rabble-Rouser amp",
            79..=85,
        ));
}

#[test]
fn enchantress_rabblerouser_amplifies_enchanted_lane_creep() {
    // Enchanted lane melee creep (19..=23 dmg, Basic attack type = 75% vs Hero) hitting L10 Lion
    // (armor 5.55, mult 0.7502): unamped = 11..=13; L25 Rabble-Rouser (+100%) = 21..=26.
    let (mut s, [e, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(25)
            .skills(&[(Ab::ENCHANT, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let lane = s.spawn_demo_melee_creep(e, Team::Dire, arena_east(220));
    s.unit(lane).hold();
    s.hero(e).cast_on(Ab::ENCHANT, lane).until_cast();
    s.unit(lane).hold();

    let m1 = s.checkpoint();
    s.unit(lane).attack(foe).until_hit_on(foe);
    s.unit(lane).stop();
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L25 Rabble-Rouser (+100%) on own Enchanted lane melee creep (Basic 75% vs Hero)",
            21..=26,
        ));

    s.hero(e).break_passives(4.s());
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.unit(lane).attack(foe).until_hit_on(foe);
    s.unit(lane).stop();
    s.observe_damage_since(m2, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Broken Rabble-Rouser (+0%) on own Enchanted lane melee creep",
            10..=13,
        ));
    s.wait_status_end(e, StatusFlags::BROKEN);
}

/// At level 20 Rabblerouser adds 80% to what an enchanted creep deals to a hero. An Ogre Mauler
/// deals the bear 37 to 48 without it, whether or not the bear's damage block holds.
#[test]
#[ignore = "pv3 RED: Rabblerouser raises the damage dealt to a Spirit Bear (live 75 to 85; dotaoss 37)"]
fn rabblerouser_raises_the_damage_dealt_to_a_spirit_bear() {
    let (mut s, [enchantress, druid]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .learn(Ab::ENCHANT, 4),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(700));
    let ogre = s.spawn_demo_neutral_at(enchantress, NeutralKind::OgreMauler, arena_east(300));
    s.advance(200.ms());
    s.hero(enchantress).cast_on(Ab::ENCHANT, ogre).until_cast();
    s.advance(100.ms());
    s.unit(ogre).at(arena_east(580));
    let mark = s.checkpoint();
    s.unit(ogre).attack(bear).until_hit_on(bear);
    s.observe_damage_since(mark, bear)
        .by_attack()
        .assert_in(Interval::data("the raised blow on the bear", 65..=95));
}
