//! Skywrath Mage base stats, growth, and Shield of the Scion innate tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::quiet;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn skywrath_base_stats_level_1_l2_and_l30() {
    // Build 7029: INT primary, STR 22 (+2.0), AGI 13 (+0.8), INT 25 (+4.1),
    // armor -2 (+13/6 = 1/6), dmg 16..26 (+25 INT = 41..51 -> avg 46), MS 325,
    // HP 200 + 22*20 = 640, Mana 75 + 25*12 = 375!
    let (mut s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(sky).max_hp.assert_eq(640);
    s.observe(sky).max_mana.assert_eq(375);
    s.observe(sky).move_speed.assert_eq(fx(325));
    s.observe(sky).attack_damage.assert_eq(46);
    s.observe(sky)
        .armor
        .assert_ratio(1, 6, "L1 Skywrath armor -2 + 13/6 = 1/6");

    // L2 (+1): STR 24 (680 HP), INT 29.1 (423 mana, dmg 50).
    s.hero(sky).level(2);
    s.observe(sky).max_hp.assert_eq(680);
    s.observe(sky).max_mana.assert_eq(423);
    s.observe(sky).attack_damage.assert_eq(50);

    // L30 (+29, no attribute bonus spent): STR 80 (1800 HP), INT 143.9 (1791 mana, dmg 164).
    s.hero(sky).level(30);
    s.observe(sky).max_hp.assert_eq(1800);
    s.observe(sky).max_mana.assert_eq(1791);
    s.observe(sky).attack_damage.assert_eq(164);
}

#[test]
fn skywrath_shield_of_the_scion_innate_starts_at_level_1() {
    let (s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: base stats live at L1.
    s.observe(sky).max_hp.assert_eq(640);
    s.observe(sky).attack_damage.assert_eq(46);
    // Shield of the Scion innate starts at ability level 1 at hero L1.
    s.observe(sky)
        .ability(Ab::SHIELD_OF_THE_SCION)
        .level
        .assert_eq(1);
}

#[test]
fn skywrath_exact_integer_agi_growth_at_l6_l11_and_l21() {
    // Live Dota 7029: AGI 13 + 0.8/lvl hits exact integers 17/21/29 at L6/L11/L21 -> armor 5/6, 3/2, 17/6.
    // (Note: L11/L21 INT 4.1f also truncates to 86/127 dmg on live Dota 7029, so excluded here.)
    let (mut s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: L1 exact armor & stats match in both engines.
    s.observe(sky)
        .armor
        .assert_ratio(1, 6, "Control: L1 Skywrath armor 1/6");

    // L6: AGI 13 + 5*0.8 = 17 exact -> armor -2 + 17/6 = 5/6.
    s.hero(sky).level(6);
    s.observe(sky).max_hp.assert_eq(840);
    s.observe(sky)
        .armor
        .assert_ratio(5, 6, "L6 Skywrath armor 5/6");

    // L11: AGI 13 + 10*0.8 = 21 exact -> armor 3/2; max_mana 867 matches in both.
    s.hero(sky).level(11);
    s.observe(sky).max_hp.assert_eq(1040);
    s.observe(sky).max_mana.assert_eq(867);
    s.observe(sky)
        .armor
        .assert_ratio(3, 2, "L11 Skywrath armor 3/2");

    // L21: AGI 13 + 20*0.8 = 29 exact -> armor 17/6; max_mana 1359 matches in both.
    s.hero(sky).level(21);
    s.observe(sky).max_hp.assert_eq(1440);
    s.observe(sky).max_mana.assert_eq(1359);
    s.observe(sky)
        .armor
        .assert_ratio(17, 6, "L21 Skywrath armor 17/6");
}

#[test]
fn shield_of_the_scion_barrier_int_stacks_independent_timers_dagon_break_and_l10r() {
    let (mut s, [sky, foe, breaker]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 4)
            .items([ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L10 Skywrath + Dagon 1 (+6 all stats, +350 mana): INT = 67.9 -> max_mana = 1229, atk_dmg = 88.
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);

    // Negative control: Dagon item damage does NOT trigger Shield of the Scion!
    s.hero(sky).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_false();

    // Positive: Arcane Bolt grants +1 INT (+12 max_mana -> 1241, +1 atk_dmg -> 89) AND ~28.5 magical barrier (10s).
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(950.ms()); // 350u / 500 u/s = 0.7s flight + 0.1s cast
    s.observe(sky).max_mana.assert_eq(1241);
    s.observe(sky).attack_damage.assert_eq(89);
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();

    // Enemy Dagon (400 Magical) on Skywrath: absorbed by 1 Scion barrier (~237 dmg vs ~266 unshielded)!
    let m_bar = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bar, sky)
        .total()
        .assert_in(Interval::data(
            "Dagon absorbed by 1 Scion barrier (~237)",
            225..=248,
        ));
    // Barrier is depleted: refreshed 2nd Dagon takes full unshielded Magical damage (~266)!
    s.hero(foe).refresh_hero(true, true);
    s.hero(sky).set_pools(100, 100);
    let m_unsh = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_unsh, sky)
        .total()
        .assert_in(Interval::data(
            "Depleted Scion barrier takes full Dagon (~266)",
            255..=280,
        ));
    s.hero(sky).set_pools(100, 100);

    // 4s later, second Arcane Bolt grants stack #2 (+2 INT -> 1253 mana, 90 dmg) AND tests independent 25s INT timer!
    s.advance(4.0.s());
    s.hero(sky)
        .talent("special_bonus_unique_skywrath_scion_shield_barrier") // L10R +5 barrier!
        .refresh_hero(true, true)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_cast();
    s.advance(950.ms());
    s.observe(sky).max_mana.assert_eq(1253);
    s.observe(sky).attack_damage.assert_eq(90);

    // Break (Viper Strike) disables gaining a 3rd Scion INT stack on Arcane Bolt!
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, sky).until_cast();
    s.wait_effect(sky, Ef::VIPER_STRIKE_SLOW);
    s.observe(sky).broken.assert_true();
    s.hero(sky)
        .refresh_hero(true, true)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_cast();
    s.advance(950.ms());
    s.observe(sky).max_mana.assert_eq(1253);
    s.wait_effect_end(sky, Ef::VIPER_STRIKE_SLOW);
    s.hero(sky).set_pools(100, 100);

    // Advance until t ~ 26.5s after bolt #1 (stack #1 expired at 25s, stack #2 still alive until ~30s -> 1241 mana!).
    s.advance(16.0.s());
    s.observe(sky).max_mana.assert_eq(1241);
    s.observe(sky).attack_damage.assert_eq(89);
    // Advance 5.0s more: stack #2 expires -> back to base 1229 mana / 88 dmg!
    s.advance(5.0.s());
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);
}

#[test]
fn shield_of_the_scion_mystic_flare_stack_count_probe() {
    // 20 Mystic Flare pulses grant +20 INT stacks (+240 max_mana, +20 atk_dmg) in both engines.
    let (mut s, [sky, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(18)
            .learn(Ab::MYSTIC_FLARE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(25)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L18 Skywrath: INT = 25 + 17*4.1 = 94.7 -> max_mana = 75 + 94*12 = 1203, atk_dmg = 115.
    s.observe(sky).max_mana.assert_eq(1203);
    s.observe(sky).attack_damage.assert_eq(115);

    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(350))
        .until_cast();
    s.advance(2.35.s());

    // 20 Mystic Flare pulses -> +20 INT (+240 max_mana = 1443, +20 atk_dmg = 135) in dotaoss; probe live Dota 7029!
    s.observe(sky).max_mana.assert_eq(1443);
    s.observe(sky).attack_damage.assert_eq(135);
}

#[test]
fn shield_of_the_scion_survives_basic_dispel() {
    // Live Dota 7029: both the Shield of the Scion magical barrier and its +1 INT stack are
    // undispellable by Basic Dispel (Purge(true, false, ...)).
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L10 Skywrath Mage: INT = 25 + 9 * 4.1 = 61.9 -> 61 -> max_mana = 75 + 61 * 12 = 807.
    s.observe(sky).max_mana.assert_eq(807);
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(950.ms());
    // Control: both barrier and +1 INT (+12 max_mana) are applied before dispel.
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();
    s.observe(sky).max_mana.assert_eq(819);

    // Basic dispel on Skywrath must NOT remove either the barrier or the INT bonus.
    s.hero(sky).dispel(false, true);
    s.advance(100.ms());
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();
    s.observe(sky).max_mana.assert_eq(819);
}

#[test]
fn shield_of_the_scion_procs_when_pipe_barrier_absorbs_all_damage() {
    // Live Dota 7029: Shield of the Scion still grants its barrier and +1 INT stack even when
    // Pipe of Insight's 450 magical barrier absorbs 100% of Arcane Bolt's damage (0 HP lost).
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, dotaoss_testkit::item("item_pipe")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: unbarriered Arcane Bolt procs Scion (+12 max_mana: 807 -> 819) and barrier.
    s.observe(sky).max_mana.assert_eq(807);
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(950.ms());
    s.observe(sky).max_mana.assert_eq(819);
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();

    // Wait out 10s barrier, pop Pipe of Insight (450 magic barrier > ~120 R1 Arcane Bolt), cast again.
    s.advance(10.2.s());
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_false();
    s.hero(sky).refresh_hero(true, true);
    s.hero(foe)
        .use_item(dotaoss_testkit::item("item_pipe"))
        .until_cast();
    s.advance(100.ms());
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(950.ms());
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();
    s.observe(sky).max_mana.assert_eq(831);
}

#[test]
fn shield_of_the_scion_procs_on_enemy_hero_illusions() {
    // Live Dota 7029: hitting an enemy Manta illusion with Arcane Bolt grants Skywrath Mage both
    // Shield of the Scion's barrier and its +1 INT stack.
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(1)
            .items([ItemId::MANTA, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(sky).max_mana.assert_eq(807);
    // Control: casting on the real hero procs Scion (+12 max_mana: 807 -> 819).
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(1.1.s());
    s.observe(sky).max_mana.assert_eq(819);

    // Wait out 10s barrier, pop Manta on foe, cast Arcane Bolt on the enemy Manta illusion -> procs Scion again!
    s.advance(10.2.s());
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_false();
    s.hero(foe).use_item(ItemId::MANTA).until_completed();
    s.advance(250.ms());
    let ill = s.illusion(foe, 0);
    s.unit(ill).hold();
    s.hero(sky).refresh_hero(true, true);
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, ill).until_cast();
    s.advance(1.1.s());
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();
    s.observe(sky).max_mana.assert_eq(831);
}

#[test]
fn shield_of_the_scion_keeps_fractional_barrier_at_even_level() {
    // Live Dota 7029: Shield of the Scion barrier is `13.5 + 1.5 * level` (L2 = 16.5).
    // Across 6 Arcane Bolts at L2: 6 * 16.5 = 99.0 barrier (vs 6 * 16 = 96.0 truncated).
    // Against L1 Lion's Dagon 1 (400 Magical vs L2 Skywrath +6 INT = 35.1 INT -> ~28.5% MR -> ~286 raw),
    // the 3-point barrier gap is directly visible in Dagon damage taken!
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(2)
            .learn(Ab::ARCANE_BOLT, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::DAGON])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: L1 Skywrath (odd level, exact integer 15.0 barrier -> 2 bolts = 30.0) isn't needed;
    // instead measure unshielded Dagon 1 first as positive control (~288), then 6 bolts at L2!
    s.hero(sky).set_pools(100, 100);
    let m_bare = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bare, sky)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: bare Dagon 1 on L2 Skywrath (~288)",
            285..=292,
        ));

    s.hero(sky).set_pools(100, 100);
    s.hero(foe).refresh_hero(true, true);
    for _ in 0..6 {
        s.hero(sky).refresh_hero(true, true);
        s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
        s.advance(1.0.s());
    }
    // 6 bolts at L2: live 7029 absorbs 6 * 16.5 = 99.0 barrier -> Dagon deals 183
    // (truncating 16.5 to 16 gives 6 * 16 = 96.0 barrier -> Dagon deals 186).
    let m_sh = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sh, sky)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "6 * 16.5 = 99.0 Scion barrier absorbs 3 more than truncated 96.0 (live 183 vs dotaoss 186)",
            182..=184,
        ));
}

#[test]
#[ignore = "pv3 RED: Shield of the Scion counts a bolt that lands on a Spirit Bear (live the barrier; dotaoss none)"]
fn shield_of_the_scion_counts_a_bolt_that_lands_on_a_spirit_bear() {
    // Live: a bolt on the Spirit Bear gives the barrier and the intelligence, one on a Golem or a
    // Familiar gives neither.
    let (mut s, [mage, druid]) = TestServer::arena([
        quiet(
            Seat::rad(HeroId::SKYWRATH_MAGE)
                .level(20)
                .learn(Ab::ARCANE_BOLT, 4),
        ),
        quiet(Seat::dire(HeroId::LONE_DRUID).east(1200).level(20)),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(1500.ms());
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(100.ms());
    let cast = s.checkpoint();
    s.hero(mage).cast_on(Ab::ARCANE_BOLT, bear).until_cast();
    s.advance(1500.ms());
    // Control: the bolt hurts.
    s.observe_damage_since(cast, bear)
        .by(Ab::ARCANE_BOLT)
        .assert_gt(0);
    s.observe(mage)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();
}
