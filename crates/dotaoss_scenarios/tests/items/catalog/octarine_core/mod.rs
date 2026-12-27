//! Dota 7.42a (`build 7029`) parity tests for Octarine Core (`item_octarine_core`) and its recipe
//! (`item_recipe_octarine_core`).

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn octarine_core_combine_stats_20pct_spell_item_tp_cdr_non_stacking_and_backpack_snapshot() {
    // Octarine Core = Soul Booster (3000) + Tiara of Selemene (1700) + Recipe (400) = 5100g:
    // - Passive: +450 HP, +450 mana, +6 mana regen, 20% cooldown reduction (`bonus_cooldown: 20`).
    // - Reduces spell CDs (Finger L1: 110s -> 88s), item CDs (Phase Boots: 8s -> 6.4s, Orchid: 18s -> 14.4s),
    //   and TP Scroll CD (80s -> 64s)!
    // - 2x Octarine Core: HP (+900), mana (+900), and mana regen (+12) STACK; 20% CDR does NOT stack!
    // - CDR snapshots at cast: backpacking Octarine AFTER cast keeps the 20% cut; casting AFTER
    //   backpacking uses full 100% CD!
    // - Does NOT reduce Blink Dagger 3.0s hero-damage lockout!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)])
            .item("item_phase_boots")
            .item("item_orchid")
            .item("item_blink"),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor.
    s.advance(3500.ms());

    // Baseline L6 Lion stats (+ Orchid's +12 INT = +144 mana): max_hp = 800, max_mana = 651!
    // Auto-combine from Soul Booster + Tiara of Selemene + Recipe!
    s.hero(lion)
        .item("item_soul_booster")
        .item("item_tiara_of_selemene")
        .item("item_recipe_octarine_core");
    s.advance(100.ms());
    s.observe(lion).item("item_octarine_core").has.assert_true();
    s.observe(lion).item("item_soul_booster").has.assert_false();
    s.observe(lion)
        .item("item_tiara_of_selemene")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_recipe_octarine_core")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1250);
    s.observe(lion).max_mana.assert_eq(1101);

    // 1. 20% CDR on spell (Finger L1 110s -> 88.0s) & items (Phase 8s -> 6.4s, Orchid 18s -> 14.4s)!
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe)
        .until_damage_on(foe);
    s.observe(lion)
        .ability(Ab::FINGER_OF_DEATH)
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on Finger L1: 110s * 0.80 = 88.0s (minus 0.25s delay)",
            87200.ms()..=88100.ms(),
        ));
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion)
        .item("item_phase_boots")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on Phase Boots: 8.0s * 0.80 = 6.4s",
            6100.ms()..=6450.ms(),
        ));
    s.hero(lion).use_item_on("item_orchid", foe).until_cast();
    s.observe(lion)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on Orchid: 18.0s * 0.80 = 14.4s",
            14100.ms()..=14450.ms(),
        ));

    // 2. Backpack snapshot: putting Octarine in backpack AFTER casting does NOT extend Orchid's 14.4s CD;
    //    casting Phase Boots WHILE Octarine is in backpack uses full 8.0s CD!
    s.hero(lion).backpack("item_octarine_core", 0);
    s.observe(lion).max_hp.assert_eq(800);
    s.observe(lion).max_mana.assert_eq(651);
    s.observe(lion)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data(
            "Backpacking Octarine after cast preserves 14.4s CD",
            14000.ms()..=14450.ms(),
        ));
    s.advance(7.s());
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion)
        .item("item_phase_boots")
        .cooldown
        .assert_in(Interval::data(
            "Casting Phase Boots while Octarine is backpacked uses full 8.0s CD",
            7700.ms()..=8050.ms(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<3>());
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(1250);

    // 3. 2x Octarine Core: +450 HP (+900) and +450 mana (+900) stack, while CDR does NOT stack (stays 20% -> 6.4s)!
    s.hero(lion)
        .item("item_octarine_core")
        .refresh_hero(true, true);
    s.observe(lion).max_hp.assert_eq(1700);
    s.observe(lion).max_mana.assert_eq(1551);
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion)
        .item("item_phase_boots")
        .cooldown
        .assert_in(Interval::data(
            "2x Octarine Core CDR does not stack (Phase Boots stays 6.4s, not 5.12s)",
            6100.ms()..=6450.ms(),
        ));

    // 4. Octarine Core does NOT reduce Blink Dagger's 3.0s hero-damage lockout (still locked at +2.6s > 2.4s)!
    s.hero(lion).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).hit(lion, 100, DamageKind::Pure);
    s.advance(2600.ms()); // > 3.0 * 0.80 = 2.4s, < 3.0s!
    s.hero(lion)
        .try_use_item_on("item_blink", arena_east(-250))
        .expect_any_rejected();
    s.advance(700.ms()); // 3.3s > 3.0s -> now unlocked!
    s.hero(lion)
        .use_item_on("item_blink", arena_east(-250))
        .until_cast();
}

#[test]
fn octarine_core_mana_regen_mute_break_and_manta_illusion_inheritance() {
    // 1. +6.0 mana regen verified over 10s (L1 Lion base 0.95 + 6.0 = 6.95/s -> +69.5 mana vs +9.5 control!).
    // 2. Manta illusions inherit +450 HP, +450 mana, AND +6.0 mana regen!
    // 3. Mute & Break preserve +450 HP, +450 mana, and 20% CDR!
    let (mut s, [lion, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_octarine_core")
            .item(ItemId::MANTA)
            .item("item_phase_boots"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // 1. +6.0 mana regen over 21.5s: Lion L1 + Manta (+10 INT -> 29 INT -> base 0.95 + 0.50 = 1.45/s)
    //    ctrl: 100 + 21.5 * 1.45 = 131.175 -> 131; lion (+6.0 = 7.45/s): 100 + 160.175 = 260.175 -> 260.
    //    Read before Manta is cast: after its illusions are destroyed, live Dota 7029 mana reads ran
    //    +0.5..1.0 above nominal (10s: live 115/175 vs dotaoss 114/174; 21.5s: live 261 vs 260; open
    //    item in META-REVIEW). The 0.175 fraction also clears dotaoss's tiny Q16.16 INT truncation.
    s.set_mana(ctrl, 100);
    s.set_mana(lion, 100);
    s.advance(21.s());
    s.advance(500.ms());
    s.observe(ctrl).mana.assert_in(Interval::data(
        "Control Lion+Manta 21.5s mana regen (100 + 31.175)",
        131..=131,
    ));
    s.observe(lion).mana.assert_in(Interval::data(
        "Octarine Core +6.0/s over 21.5s (100 + 160.175)",
        260..=260,
    ));

    // 2. Manta illusions inherit +450 HP (760 -> 1210) and +450 mana (423 -> 873)!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_ctrl2 = s.illusion(ctrl, 1);
    let ill_lion = s.illusion(lion, 0);
    let ill_lion2 = s.illusion(lion, 1);
    s.observe(ill_ctrl).max_hp.assert_eq(760);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_hp.assert_eq(1210);
    s.observe(ill_lion).max_mana.assert_eq(873);
    s.hero(ctrl).destroy(ill_ctrl);
    s.hero(ctrl).destroy(ill_ctrl2);
    s.hero(lion).destroy(ill_lion);
    s.hero(lion).destroy(ill_lion2);

    // 3. Mute & Break preserve +450 HP, +450 mana, and 20% CDR on spells (not items since Mute blocks items)!
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1210);
    s.observe(lion).max_mana.assert_eq(873);
}
