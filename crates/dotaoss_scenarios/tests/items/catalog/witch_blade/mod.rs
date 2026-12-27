//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Witch Blade (`item_witch_blade`)
//! and its paid recipe (`item_recipe_witch_blade`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn witch_blade_recipe_combine_stats_four_tick_timeline_slow_and_spell_amp() {
    // Witch Blade (`item_witch_blade`, cost 2775):
    //   Recipe: item_oblivion_staff (1625) + item_chainmail (500) +
    //           item_recipe_witch_blade (650) = 2775.
    //   Passive: +40 AS, +12 INT (+144 mana, +0.6 mana/s), +1.5 mana/s (total +2.1/s),
    //            +5 armor, +300 projectile speed.
    //   Proc (`CD 9.0s`, `4.0s` duration): True Strike on proc attack, -25% MS slow (290 -> 217.5),
    //     deals `0.75 * caster INT` Magical damage every 1.0s for 4 ticks (at t = 1, 2, 3, 4s).
    // Lion L1 (19 INT, 303 mana, 0.95 mana/s, 3.0 armor):
    //   + Witch Blade (+12 INT -> 31 INT): max_mana = 447, armor = 8.0, mana regen = 3.05/s.
    //   + Mystic Staff (+25 INT -> 56 INT): 0.75 * 56 = 42.0 raw magic per tick!
    //   On Lion L1 foe (27.375% MR -> mult 0.72625):
    //     1 tick = 30.50 (30..31), 2 ticks = 61.01 (60..62), 3 ticks = 91.51 (91..92), 4 ticks = 122.01 (121..123).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_witch_blade");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_witch_blade")
        .has
        .assert_true();
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));

    // Combine Oblivion Staff + Chainmail + Recipe -> Witch Blade.
    s.hero(lion)
        .item("item_oblivion_staff")
        .item("item_chainmail");
    s.advance(200.ms());
    s.observe(lion).item("item_witch_blade").has.assert_true();
    s.observe(lion)
        .item("item_recipe_witch_blade")
        .has
        .assert_false();
    s.observe(lion).max_mana.assert_eq(447);
    s.observe(lion).armor.assert_eq(fx(8));

    // Mana regen: (0.95 + 0.6 + 1.5) = 3.05/s -> +30.5 over 10s from 100 -> 130..132.
    s.set_mana(lion, 100);
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "Lion L1 + Witch Blade mana regen: 3.05/s * 10s from 100 = 130.5",
        129..=132,
    ));

    // Add Mystic Staff (+25 INT -> 56 INT total -> 42.0 raw dmg/tick) and verify full 4-tick timeline!
    s.hero(lion).item("item_mystic_staff");
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Witch Blade -25% MS slow: 290 * 0.75 = 217.5",
        Fixed::from_ratio(217, 1)..=Fixed::from_ratio(218, 1),
    ));
    s.observe(lion)
        .item("item_witch_blade")
        .cooldown
        .assert_in(Interval::data("Witch Blade 9.0s CD", 8.5.s()..=9.0.s()));

    // Timeline mid-beat reads: t+0.4s (0 ticks), t+1.4s (1 tick = 30.5), t+2.4s (2 = 61), t+3.4s (3 = 91.5), t+4.4s (4 = 122, expired).
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_eq(0);
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data(
            "Witch Blade tick 1: 42 * 0.72625 = 30.5",
            30..=32,
        ));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Witch Blade tick 2: 61.0", 60..=62));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Witch Blade tick 3: 91.5", 91..=93));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Witch Blade tick 4 total: 122.0", 121..=124));
    s.observe(foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
fn witch_blade_true_strike_dispel_bkb_break_and_illusion_no_proc() {
    // 1. True Strike on proc attack: hits reliably through 4x Butterfly evasion (~82% evasion).
    // 2. Basic dispel removes Witch Blade slow and stops remaining ticks.
    // 3. Break does NOT disable item passive Witch Blade proc.
    // 4. Manta illusion inherits +12 INT (+144 mana), excludes raw +5 armor, and does NOT proc Witch Blade!
    let (mut s, [lion, evasion_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_witch_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_butterfly")
            .item("item_butterfly")
            .item("item_butterfly")
            .item("item_butterfly"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(900)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Break does NOT block Witch Blade proc, and True Strike guarantees hit through 4x Butterfly!
    s.hero(lion)
        .control(Target::None, ControlKind::Break, 3.s());
    s.hero(lion).attack(evasion_foe).until_hit_on(evasion_foe);
    s.hero(lion).hold();
    s.observe(evasion_foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_true();

    // 2. Basic dispel strips Witch Blade debuff immediately (0 ticks dealt after dispel).
    let m_disp = s.checkpoint();
    s.dispel(evasion_foe, false, false);
    s.advance(100.ms());
    s.observe(evasion_foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_false();
    s.advance(2.s());
    s.observe_damage_since(m_disp, evasion_foe)
        .by_item("item_witch_blade")
        .assert_eq(0);

    // 3. BKB target: move evasion_foe to east(1100) first so bkb_foe stands cleanly at east(400).
    //    Check whether BKB suppresses Witch Blade slow (290 MS) while DoT deals reduced 40% magic dmg (7)!
    s.hero(evasion_foe).at(dotaoss_testkit::arena_east(1100));
    s.hero(lion).refresh();
    s.hero(bkb_foe).at(dotaoss_testkit::arena_east(400));
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(lion).attack(bkb_foe).until_hit_on(bkb_foe);
    s.hero(lion).hold();
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));
    s.advance(1.4.s());
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data(
            "Witch Blade tick 1 through BKB (+60% MR): 23.25 * 0.72625 * 0.40 = 6.75",
            6..=8,
        ));

    // 4. Manta illusion: inherits +12 INT (+144 mana -> 303 + 120 + 144 = 567),
    //    excludes raw +5 armor (44/6 = 7.333), and does NOT proc Witch Blade!
    s.hero(bkb_foe).at(dotaoss_testkit::arena_east(1200));
    s.hero(lion).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(567);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion excludes Witch Blade raw +5 armor (44/6 = 7.333)",
        Fixed::from_ratio(731, 100)..=Fixed::from_ratio(736, 100),
    ));
    s.advance(8.s()); // wait for BKB to expire on bkb_foe
    s.unit(ill).attack(bkb_foe).until_hit_on(bkb_foe);
    s.unit(ill).stop();
    s.observe(bkb_foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_false();
}

#[test]
fn witch_blade_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_witch_blade"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_witch_blade")
        .has
        .assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_witch_blade")
        .expect_any_rejected();
}

#[test]
fn witch_blade_slow_scales_with_evolved_item_potency() {
    // Witch Blade's `slow = 25` is `apply_effectiveness`: Evolved's `bonus_potency = 20` scales
    // it to 30% -> 290 * 0.70 = 203 MS (control without Evolved: 290 * 0.75 = 217.5). Evolved's
    // +20 INT also lifts the 0.75 * INT poison: (18 + 12 + 20) * 0.75 * 0.72625 = 27.2 -> 28 per
    // tick vs (18 + 12) * 0.75 * 0.72625 = 16.3 -> 17 (equal in both engines).
    let (mut s, [lion, ctrl, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_witch_blade")
            .neutral(4, "item_fallen_sky", Some(item("item_enhancement_evolved"))),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_east(-400))
            .no_auto_attack()
            .item("item_witch_blade"),
        Seat::dire(HeroId::LION).level(1).east(500).passive(),
        Seat::dire(HeroId::LION).level(1).offset(100, 400).passive(),
    ])
    .build();

    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Witch Blade 25% slow * 1.20 Evolved potency = 30% -> 290 * 0.70",
        Fixed::from_int(203)..=Fixed::from_int(203),
    ));
    s.hero(ctrl).attack(foe2).until_hit_on(foe2);
    s.hero(ctrl).hold();
    s.advance(200.ms());
    s.observe(foe2).move_speed.assert_in(Interval::data(
        "Control: Witch Blade 25% slow -> 290 * 0.75",
        Fixed::from_ratio(435, 2)..=Fixed::from_ratio(435, 2),
    ));
    s.advance(1.s());
    let m = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data(
            "1 poison tick: 50 INT * 0.75 * 0.72625 = 27.2, rounded up",
            28..=28,
        ));
    s.observe_damage_since(m, foe2)
        .by_item("item_witch_blade")
        .assert_in(Interval::data(
            "1 poison tick: 30 INT * 0.75 * 0.72625 = 16.3, rounded up",
            17..=17,
        ));
}

#[test]
fn witch_blade_backpacked_mid_flight_procs_nothing_on_impact() {
    // Live Dota 7.42a (`7029`): Witch Blade's slow and poison come from its own modifier when the
    // attack lands; moved to the backpack while the projectile flies (no damage yet 0.5s after
    // the order in both engines), the hit lands as a plain attack (56 and 54 in two runs) with no
    // slow (290 MS) and no poison (217.5 MS and 75 damage by +2.2s with them).
    // Control (same attack, no swap): the hit slows the foe to 290 * 0.75 = 217.5.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_witch_blade"),
        Seat::dire(HeroId::LION).level(1).east(590).passive(),
    ])
    .build();

    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Control: Witch Blade 25% slow -> 290 * 0.75",
        Fixed::from_ratio(435, 2)..=Fixed::from_ratio(435, 2),
    ));

    // Let slow, poison and the 9s proc cooldown run out.
    s.advance(4.5.s());
    s.hero(lion).refresh();
    s.set_hp(foe, 560);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lion).attack(foe);
    s.advance(500.ms());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.hero(lion).backpack("item_witch_blade", 0);
    s.hero(lion).hold();
    s.advance(700.ms());
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.advance(1.5.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "The plain hit only: Lion L1 + 12 INT (60..66) * 0.85 = 51..56.1, rounded up",
        51..=57,
    ));
}

#[test]
fn witch_blade_disjointed_attack_starts_cooldown_and_ticks_read_int_dynamically() {
    // Live Dota 7029:
    // 1. Blink-disjointing a ranged Witch Blade attack still puts Witch Blade on its 9s cooldown
    //    (started at attack launch), while applying no slow debuff on the dodged target.
    // 2. Equipping Mystic Staff (+25 INT) and Kaya (+16 INT, +10% amp) AFTER the debuff lands
    //    dynamically raises every remaining poison tick (`floor(72 * 0.75) * 1.10 * 0.726 = ~43` on Lion).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_witch_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(580)
            .item("item_blink")
            .item("item_heart")
            .passive(),
    ])
    .build();

    // 1. Disjoint mid-flight with Blink Dagger: no slow debuff, Witch Blade IS on ~8.5s cooldown!
    s.hero(lion).attack(foe);
    s.advance(550.ms()); // past Lion ~0.43s attack point, projectile flying
    s.hero(lion).hold();
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1300))
        .until_cast();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(EffectId::WITCH_BLADE_SLOW)
        .assert_false();
    s.observe(lion)
        .item("item_witch_blade")
        .cooldown
        .assert_in(Interval::data(
            "Witch Blade cooldown started on launch despite Blink disjoint (~7.7..8.5s left)",
            7.4.s()..=8.6.s(),
        ));

    // 2. Dynamic INT & spell amp: land Witch Blade at 31 INT, then immediately equip 3x Staff of
    //    Wizardry (+30 INT -> 61 INT; does not combine with Witch Blade) + Kaya (+16 INT, +6% amp -> 77 INT):
    //    Check per-tick accumulation at +1.4s, +2.4s, +3.4s, +4.4s!
    //    77 INT * 0.75 * 1.06 * 0.72625 = 44.45 -> ~45 per tick; 3 ticks ~135, 4 ticks ~180.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).hold();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.hero(lion)
        .item("item_staff_of_wizardry")
        .item("item_staff_of_wizardry")
        .item("item_staff_of_wizardry")
        .item("item_kaya");
    s.advance(1.4.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data(
            "Tick 1 at dynamic 77 INT + Kaya 6% amp (~45)",
            43..=47,
        ));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Tick 2 cumulative (~90)", 87..=93));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Tick 3 cumulative (~135)", 131..=139));
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("Tick 4 cumulative (~180)", 175..=185));
}
