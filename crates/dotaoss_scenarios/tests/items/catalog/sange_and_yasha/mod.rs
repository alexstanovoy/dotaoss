//! Dota 7.42a (`build 7029`) parity tests for Sange and Yasha (`item_sange_and_yasha`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

mod legacy_non_vscript;

#[test]
fn sange_and_yasha_combine_stats_status_resist_slow_resist_regen_amp_and_cross_lineage() {
    // Sange and Yasha = Sange (2000) + Yasha (2000) = 4000g (ALWAYS disassemblable!):
    // - Passive: +16 STR (+320 HP, +1.6 HP regen, +16 dmg on STR), +16 AGI (+2.6667 armor, +16 AS),
    //   +20 bonus AS, +10% MS (melee & ranged), +16% Status Resistance, +30% Slow Resistance, +20% HP Regen Amp.
    // - Cross-lineage non-stacking: Yasha/Manta/2nd S&Y MS does NOT stack (max +10% wins);
    //   2x S&Y STR/AGI stack, while MS/Status Resist/Slow Resist/HP Regen Amp do NOT!
    let (mut s, [es, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(120),
        Seat::dire(HeroId::SVEN)
            .level(7)
            .east(350)
            .skills(&[(Ab::STORM_BOLT, 4)])
            .item("item_diffusal_blade"),
    ])
    .passive()
    .build();

    // Auto-combine from Sange + Yasha!
    s.hero(es).item("item_sange").item("item_yasha");
    s.advance(100.ms());
    s.observe(es).item("item_sange_and_yasha").has.assert_true();
    s.observe(es).item("item_sange").has.assert_false();
    s.observe(es).item("item_yasha").has.assert_false();

    // ES L1 + S&Y: HP 640 + 320 = 960, armor 4 + 16/6 = 20/3, avg dmg 56 + 16 = 72,
    // MS 315 * 1.10 = 346.5 (693/2)!
    s.observe(es).max_hp.assert_eq(960);
    s.observe(es).armor.assert_eq(Fixed::from_ratio(20, 3));
    s.observe(es).attack_damage.assert_eq(72);
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(693, 2));

    // 1. +16% Status Resistance via real AoE spell (Sven L4 Storm Bolt = 1.75s stun on both ES and ctrl):
    //    On ES with S&Y: 1.75 * 0.84 = 1.47s; on ctrl: full 1.75s!
    //    At +1.10s both stunned; at +1.60s ES is free while ctrl is STILL stunned!
    s.hero(foe).cast_on(Ab::STORM_BOLT, es).until_damage_on(es);
    s.advance(1100.ms());
    s.observe(es).stunned.assert_true();
    s.observe(ctrl).stunned.assert_true();
    s.advance(500.ms()); // t = 1.60s (> 1.47s, < 1.75s)
    s.observe(es).stunned.assert_false();
    s.observe(ctrl).stunned.assert_true();
    s.advance(400.ms());

    // 2. +30% Slow Resistance: Diffusal Blade Inhibit step 3 (t=2.0s) is 60% slow;
    //    On ctrl: 315 * (1 - 0.60) = 126;
    //    On ES with S&Y (+10% MS, 30% slow resist -> 60% * 0.70 = 42% slow -> net 1 + 0.10 - 0.42 = 0.68):
    //    315 * 0.68 = 214.2 (1071/5)!
    //    Note: Inhibit duration is ALSO reduced by 16% status resist (4.0 * 0.84 = 3.36s, step length 0.672s ->
    //    at t=1.6s: step 3 on ES = 60% * 0.70 = 42% slow -> 214.2)!
    s.hero(foe)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.advance(1600.ms()); // ES step 3 (2 * 0.672 = 1.344s .. 2.016s) -> 60% * 0.70 = 42% slow!
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1071, 5)); // 214.2
    s.advance(2.s()); // wait for Inhibit to expire

    // 3. +20% HP Regen Amp: ES L1 base regen = 3.2 (22 STR * 0.1 + 1.0); with S&Y (+16 STR -> +1.6 = 4.8) * 1.20 = 5.76/s!
    //    Over 10s from 200 HP: ctrl = 200 + 32 = 232; ES = 200 + 57.6 = 257.6 -> 257..=258!
    s.set_hp(ctrl, 200);
    s.set_hp(es, 200);
    s.advance(10.s());
    s.observe(ctrl).hp.assert_in(Interval::data(
        "Control ES 10s HP regen (200 + 32)",
        231..=233,
    ));
    s.observe(es).hp.assert_in(Interval::data(
        "S&Y +16 STR & +20% HP regen amp over 10s (200 + 57.6)",
        257..=259,
    ));

    // 4. Cross-lineage non-stacking: adding Yasha (+8% MS), Manta (+6% MS), and a 2nd S&Y (+10% MS):
    //    MS stays +10% (346.5!), while 2nd S&Y's +16 STR (+320 HP) & +16 AGI (+2.6667 armor) DO stack!
    s.hero(es).item("item_yasha").item("item_sange_and_yasha");
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(693, 2)); // still 346.5!
    s.observe(es).max_hp.assert_eq(1280); // 640 + 320 + 320
}

#[test]
fn sange_and_yasha_mute_break_backpack_and_manta_illusion() {
    // 1. Manta illusions inherit S&Y's +16 STR (+320 HP), +16 AGI (+2.6667 armor), AND +10% MS (beating Manta's +6%)!
    // 2. Mute & Break preserve all S&Y passive stats; backpack removes & restores after 6s mute!
    let (mut s, [es, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_sange_and_yasha")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Manta illusion inherits S&Y's +16 STR (840 -> 1160 HP), +16 AGI (25/3 -> 33/3 = 11 armor), +10% MS (346.5 vs 333.9)!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_ctrl2 = s.illusion(ctrl, 1);
    let ill_es = s.illusion(es, 0);
    let ill_es2 = s.illusion(es, 1);
    s.observe(ill_ctrl).max_hp.assert_eq(840);
    s.observe(ill_ctrl)
        .move_speed
        .assert_eq(Fixed::from_ratio(3339, 10)); // 333.9 (Manta +6%)
    s.observe(ill_es).max_hp.assert_eq(1160);
    s.observe(ill_es).armor.assert_eq(Fixed::from_int(11));
    s.observe(ill_es)
        .move_speed
        .assert_eq(Fixed::from_ratio(693, 2)); // 346.5 (S&Y +10% beats Manta +6%!)
    s.hero(ctrl).destroy(ill_ctrl);
    s.hero(ctrl).destroy(ill_ctrl2);
    s.hero(es).destroy(ill_es);
    s.hero(es).destroy(ill_es2);

    // Mute & Break preserve S&Y stats!
    s.hero(es).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(1160);
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(693, 2));
    s.advance(2.s());

    // Backpack drops to Manta-only (840 HP, 333.9 MS); unbackpack restores after 6s mute!
    s.hero(es).backpack("item_sange_and_yasha", 0);
    s.observe(es).max_hp.assert_eq(840);
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(3339, 10));
    s.advance(5500.ms());
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(es).max_hp.assert_eq(840);
    s.advance(3.5.s());
    s.observe(es).max_hp.assert_eq(1160);
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(693, 2));
}

#[test]
fn sange_and_yasha_amplifies_lifesteal_and_does_not_stack_status_resist_with_sange() {
    let (mut s, [es, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1).items([
            "item_sange_and_yasha",
            "item_sange",
            "item_rapier",
            "item_lifesteal",
        ]),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(120)
            .items(["item_rapier", "item_lifesteal"]),
        Seat::dire(HeroId::SVEN)
            .level(7)
            .east(350)
            .skills(&[(Ab::STORM_BOLT, 4)])
            .items(["item_heart", "item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // 1. S&Y (+20% restoration amp) + Morbid Mask (18% attack lifesteal) vs bare Morbid Mask:
    //    Check whether S&Y amplifies attack lifesteal by +20% (and Sange does NOT stack with S&Y!).
    s.hero(ctrl).set_vitals(Some(200), None);
    let ctrl_hp0 = s.observe(ctrl).hp;
    s.hero(ctrl).attack(foe).until_hit_on(foe);
    s.hero(ctrl).hold();
    s.advance(100.ms());
    // L1 ES + Rapier = 406 avg dmg vs L7 Sven (6.3 armor -> 0.725x) = ~294 dmg -> 18% LS = ~53 HP.
    (s.observe(ctrl).hp - ctrl_hp0).assert_in(Interval::data(
        "Control Morbid Mask 18% lifesteal (~56 HP)",
        48..=62,
    ));

    s.hero(es).set_vitals(Some(200), None);
    let es_hp0 = s.observe(es).hp;
    s.hero(es).attack(foe).until_hit_on(foe);
    s.hero(es).hold();
    s.advance(100.ms());
    // ES + S&Y (+16 STR) + Sange (+16 STR) + Rapier = 438 avg dmg * 0.725 = ~318 dmg;
    // 18% LS = 57.2, * 1.20 S&Y restoration amp = ~68.6 HP!
    (s.observe(es).hp - es_hp0).assert_in(Interval::data(
        "S&Y + Sange + Morbid Mask lifesteal (~80 HP)",
        74..=86,
    ));

    // 2. S&Y (16% SR) + Sange (12% SR) do NOT stack status resistance (stays 16%, NOT 26.08%):
    //    Storm Bolt 1.75s * 0.84 = 1.47s (at 1.38s STILL stunned; with stacked 26% would end at 1.29s!).
    s.hero(foe).cast_on(Ab::STORM_BOLT, es).until_damage_on(es);
    s.advance(1.38.s());
    s.observe(es).stunned.assert_true();
    s.advance(200.ms());
    s.observe(es).stunned.assert_false();
}
