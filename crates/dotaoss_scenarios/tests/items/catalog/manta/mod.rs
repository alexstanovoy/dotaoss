//! Comprehensive parity scenarios for Manta Style (`item_manta` + `item_recipe_manta`,
//! Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 4550 (`item_yasha` 2000 + `item_diadem` 1000 + `item_recipe_manta` 1550).
//! Carried: `+10` STR, `+26` AGI, `+10` INT, `+15` AS, `+6%` MS (Yasha family non-stacking).
//! Active Mirror Image (`NO_TARGET | DONT_RESUME_ATTACK`, `125` mana, `34 s` CD):
//! `0.1 s` invulnerable + stunned split, basic dispel, disjoints projectiles, spawns 2 illusions
//! for `18 s` (`33%` melee / `25%` ranged outgoing damage, `300%` incoming damage), recast kills
//! previous illusions.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, Fixed, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn manta_recipe_combine_stats_yasha_ms_non_stacking_and_backpack() {
    // L1 Lion: STR 18 (560 HP), AGI 18 (3.0 armor), INT 19 (303 mana), dmg 51, MS 290.
    // With Manta: +10 STR (760 HP), +26 AGI (44/6 armor), +10 INT (423 mana, 61 dmg), +6% MS (307.4).
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(600)])
            .passive()
            .build();

    s.hero(lion).item("item_recipe_manta");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_manta").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    s.hero(lion).item("item_yasha").item("item_diadem");
    s.advance(200.ms());
    s.observe(lion).item("item_manta").has.assert_true();
    s.observe(lion).item("item_recipe_manta").has.assert_false();
    s.observe(lion).max_hp.assert_eq(760);
    s.observe(lion).max_mana.assert_eq(423);
    s.observe(lion).attack_damage.assert_eq(61);
    s.observe(lion)
        .armor
        .assert_ratio(44, 6, "L1 Lion 18 + 26 AGI = 44/6 armor");
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Lion 290 * 1.06 = 307.4 MS",
        Fixed::from_ratio(3073, 10)..=Fixed::from_ratio(3075, 10),
    ));

    // Yasha MS% non-stacking: adding Yasha (+6% MS) or a 2nd Manta keeps MS at 307.4 (not +12%).
    s.hero(lion).item("item_yasha");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Manta + Yasha non-stacking MS stays 307.4",
        Fixed::from_ratio(3073, 10)..=Fixed::from_ratio(3075, 10),
    ));

    // Drop Yasha, backpack Manta -> loses all stats; unbackpack restores after 6 s mute; drop loses stats.
    s.hero(lion).drop_item("item_yasha", arena_east(-40));
    s.advance(200.ms());
    s.hero(lion).backpack("item_manta", 0);
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.hero(lion).unbackpack("item_manta", 0);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(760);
    s.hero(lion).drop_item("item_manta", arena_east(40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
}

#[test]
fn manta_split_invuln_dispel_disjoint_melee_ranged_ratios_duration_and_recast() {
    let (mut s, [tide, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(120)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .items(["item_rod_of_atos", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1) Basic dispel: Rod of Atos roots Tidehunter, Manta Style dispels root, costs 125 mana,
    //    sets 34 s CD, makes caster invulnerable+stunned during 0.1 s split, spawns 2 illusions!
    s.hero(foe)
        .use_item_on("item_rod_of_atos", tide)
        .until_cast();
    s.advance(400.ms());
    s.observe(tide).rooted.assert_true();

    s.hero(tide).set_vitals(None, Some(250));
    s.hero(tide).use_item("item_manta").until_cast();
    s.observe(tide).invulnerable.assert_true();
    s.observe(tide).stunned.assert_true();
    s.advance(250.ms());
    s.observe(tide).rooted.assert_false();
    s.observe(tide).invulnerable.assert_false();
    s.observe(tide)
        .mana
        .assert_in(Interval::data("250 - 125 mana cost = 125", 124..=127));
    s.observe(tide)
        .item("item_manta")
        .cooldown
        .assert_in(Interval::data("34 s Manta CD", 33.4.s()..=34.1.s()));

    let m_illu0 = s.illusion(tide, 0);
    let m_illu1 = s.illusion(tide, 1);
    s.unit(m_illu0).stop();
    s.unit(m_illu1).stop();
    s.observe(m_illu0).alive.assert_true();
    s.observe(m_illu1).alive.assert_true();

    // Melee illusion outgoing = 33% of Tidehunter base+STR dmg (60..=66 -> ~20-22 raw -> vs CM 2.67 armor = 17..=19).
    let m_out_m = s.checkpoint();
    s.unit(m_illu0).attack(foe).until_hit_on(foe);
    s.unit(m_illu0).stop();
    s.observe_damage_since(m_out_m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "melee illusion 33% outgoing (~17..=19)",
            16..=20,
        ));

    // Melee illusion incoming = 300%: Dragon Slave L1 (85 magic dmg vs Tidehunter+Manta ~28% MR
    // -> ~61 on hero, 300% = ~184 HP lost on illusion!).
    let hp_illu0 = s.observe(m_illu0).hp;
    let hp_hero0 = s.observe(tide).hp;
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(450.ms());
    (hp_hero0 - s.observe(tide).hp).assert_in(Interval::data(
        "hero takes 100% L1 Dragon Slave (~45 HP)",
        41..=51,
    ));
    (hp_illu0 - s.observe(m_illu0).hp).assert_in(Interval::data(
        "melee illusion takes 300% L1 Dragon Slave (~140 HP)",
        125..=155,
    ));

    // Recasting Manta kills previous illusions cleanly!
    s.hero(tide)
        .refresh_hero(true, true)
        .use_item("item_manta")
        .until_cast();
    s.advance(250.ms());
    s.observe(m_illu0).alive.assert_false();
    s.observe(m_illu1).alive.assert_false();
    let m_illu2 = s.illusion(tide, 0);
    let m_illu3 = s.illusion(tide, 1);
    s.hero(tide).destroy(m_illu2).destroy(m_illu3);

    // 2) Ranged Lion (Silenced & Broken — both allow Manta!): 25% outgoing damage
    //    (base 48..=54 + 10 INT = 58..=64 -> 25% = 14.5..=16 raw -> vs 3 armor = 12..=14 dmg).
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s())
        .use_item("item_manta")
        .until_cast();
    s.advance(250.ms());
    let r_illu0 = s.illusion(lion, 0);
    let r_illu1 = s.illusion(lion, 1);
    s.unit(r_illu0).stop();
    s.unit(r_illu1).stop();
    s.advance(100.ms());
    let m_out_r = s.checkpoint();
    s.unit(r_illu0).attack(foe).until_hit_on(foe);
    s.unit(r_illu0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_out_r, foe)
        .by_attack()
        .assert_in(Interval::data(
            "ranged illusion 25% outgoing (~12..=14)",
            11..=15,
        ));

    // Illusions expire after 18 s duration.
    s.advance(18.2.s());
    s.observe(r_illu0).alive.assert_false();
    s.observe(r_illu1).alive.assert_false();

    // 3) Disjoint incoming Rod of Atos projectile mid-flight (from 700 u away -> ~0.37 s flight).
    s.hero(foe).at(arena_east(700)).refresh_hero(true, true);
    s.hero(tide).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_rod_of_atos", tide)
        .until_cast();
    s.advance(150.ms());
    s.hero(tide).use_item("item_manta").until_cast();
    s.advance(500.ms());
    s.observe(tide).rooted.assert_false();

    // Mute blocks Manta (put rejected check last).
    s.hero(tide).refresh_hero(true, true).mute(3.s());
    s.hero(tide)
        .try_use_item("item_manta")
        .expect_any_rejected();
}

#[test]
fn manta_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_manta", "item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(dotaoss_proto::Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_item("item_manta");
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion).item("item_manta").cooldown.assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_manta")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 33.3)",
            33.0.s()..=33.4.s(),
        ));
}

/// The hero and his two images split over his own spot and ones 108 units from it, shuffled: in ten
/// splits live's Sven or an image of his stood on the spot every time and the others 108 off.
#[test]
#[ignore = "pv3 RED: Manta Style spreads its images 72 units from where their owner stood: on live they stand on the spot itself or 108 off"]
fn manta_images_stand_108_units_from_their_owners_spot() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item("item_manta"),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(300.ms());
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(200.ms());
    for ordinal in 0..2 {
        let image = s.illusion(sven, ordinal);
        // Control: it stands somewhere in the formation, whose corner is 108 by 108.
        s.observe(image).pos.assert_within(
            ARENA_WEST,
            Interval::data("108 * sqrt 2", Fixed::ZERO..=Fixed::from_int(153)),
        );
        for (dx, dy) in [(72, 0), (0, 72), (-72, 0), (0, -72)] {
            s.observe(image)
                .pos
                .assert_outside(arena_offset(dx, dy), Fixed::from_int(20));
        }
    }
}
