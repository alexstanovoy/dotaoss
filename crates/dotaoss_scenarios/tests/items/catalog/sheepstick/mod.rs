//! Dota 7.42a (`build 7029`) parity tests for Scythe of Vyse (`item_sheepstick`) and its recipe
//! (`item_recipe_sheepstick`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn sheepstick_combine_stats_hex_140ms_controls_duration_strong_dispel_and_illusion_kill() {
    // Scythe of Vyse = Mystic Staff (2800) + Tiara of Selemene (1700) + Recipe (700) = 5200g:
    // - Passive: +30 INT (+360 max mana, +3.75% MR, +30 dmg on INT), +8.5 mana regen.
    // - Active Hex (`modifier_sheepstick_debuff`, `EffectId(186)`): 250 mana, 20.0s CD, 800 range,
    //   2.8s duration, sets MS to 140, applies Hexed + Silenced + Muted + Disarmed (NOT Broken!),
    //   Strong-dispellable ONLY (Basic dispel does NOT remove Hex!), instantly destroys enemy illusions!
    let (mut s, [lion, es]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(350)
            .item("item_phase_boots")
            .item(ItemId::MANTA)
            .skills(&[(Ab::FISSURE, 1)]),
    ])
    .passive()
    .build();

    // Auto-combine from Mystic Staff + Tiara of Selemene + Recipe!
    s.hero(lion)
        .item("item_mystic_staff")
        .item("item_tiara_of_selemene")
        .item("item_recipe_sheepstick");
    s.advance(100.ms());
    s.observe(lion).item("item_sheepstick").has.assert_true();
    s.observe(lion).item("item_mystic_staff").has.assert_false();
    s.observe(lion)
        .item("item_tiara_of_selemene")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_recipe_sheepstick")
        .has
        .assert_false();

    // Lion L1 + Sheepstick (+30 INT): max_mana = 303 + 360 = 663, avg dmg = 51 + 30 = 81.
    s.observe(lion).max_mana.assert_eq(663);
    s.observe(lion).attack_damage.assert_eq(81);

    // 1. Cast Hex on ES (carrying Phase Boots +55 & Manta +6%): 250 mana spent (663 -> 413), 20.0s CD,
    //    base MS set to 140 -> with Phase +55 & Manta +6%: (140 + 55) * 1.06 = 206.7 (2067/10)!
    //    Applies Hexed+Silenced+Muted+Disarmed (NOT Broken!).
    s.hero(lion).use_item_on("item_sheepstick", es).until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Sheepstick costs 250 mana (663 -> 413)",
        413..=415,
    ));
    s.observe(lion)
        .item("item_sheepstick")
        .cooldown
        .assert_in(Interval::data(
            "Sheepstick CD = 20.0s",
            19700.ms()..=20050.ms(),
        ));
    s.observe(es).hexed.assert_true();
    s.observe(es).silenced.assert_true();
    s.observe(es).muted.assert_true();
    s.observe(es).disarmed.assert_true();
    s.observe(es).broken.assert_false();
    s.observe(es).has_effect(Ef(186)).assert_true();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(2067, 10)); // (140 + 55) * 1.06 = 206.7
    // Hex blocks spells AND items!
    s.hero(es)
        .try_cast_on(Ab::FISSURE, lion)
        .expect_any_rejected();
    s.hero(es)
        .try_use_item("item_phase_boots")
        .expect_any_rejected();

    // 2. Basic dispel does NOT remove Hex (`SPELL_DISPELLABLE_YES_STRONG`), while 2.8s duration expires naturally!
    s.advance(1200.ms());
    s.dispel(es, false, false);
    s.observe(es).hexed.assert_true();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(2067, 10));
    s.advance(1100.ms()); // t=2.3s < 2.8s
    s.observe(es).hexed.assert_true();
    s.advance(800.ms()); // t=3.1s > 2.8s
    s.observe(es).hexed.assert_false();
    s.observe(es).has_effect(Ef(186)).assert_false();
    // ES + Phase (+55) + Manta (+6%): 370 * 1.06 = 392.2
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));

    // 3. Strong dispel DOES remove Hex immediately!
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on("item_sheepstick", es)
        .until_cast();
    s.observe(es).hexed.assert_true();
    s.dispel(es, true, false);
    s.observe(es).hexed.assert_false();
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));

    // 4. Instantly destroys enemy illusion!
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(es, 0);
    let ill2 = s.illusion(es, 1);
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on("item_sheepstick", ill1)
        .until_cast();
    s.advance(200.ms());
    s.observe(ill1).alive.assert_false();
    s.hero(es).destroy(ill2);
}

#[test]
fn sheepstick_linkens_lotus_bkb_controls_mana_regen_backpack_cd_and_manta_illusion() {
    // 1. Manta illusions inherit +30 INT (+360 max mana) and +8.5 mana regen!
    // 2. Linken's Sphere blocks Hex; Lotus Orb reflects Hex back onto caster!
    // 3. Silenced CAN cast Sheepstick; backpack ticks 20s CD at 0.5x; Muted CANNOT cast!
    let (mut s, [lion, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_sheepstick"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(400)
            .item("item_sphere")
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    // 1. +8.5 mana regen + 30 INT (+1.5/s) = +10.0/s over ctrl over 21.5s:
    //    ctrl: 100 + 21.5 * 1.45 = 131.175 -> 131; lion: 100 + 21.5 * 11.45 = 346.175 -> 346.
    //    Read before Manta is cast: after its illusions are destroyed, live Dota 7029 mana reads ran
    //    +0.5..0.75 above nominal (10s: live 115/215 vs dotaoss 114/214; open item in META-REVIEW).
    //    The 0.175 fraction also clears dotaoss's tiny Q16.16 INT-regen truncation.
    s.set_mana(ctrl, 100);
    s.set_mana(lion, 100);
    s.advance(21.s());
    s.advance(500.ms());
    s.observe(ctrl).mana.assert_in(Interval::data(
        "Control Lion+Manta 21.5s mana regen (100 + 31.175)",
        131..=131,
    ));
    s.observe(lion).mana.assert_in(Interval::data(
        "Sheepstick +30 INT (+1.5) & +8.5 mana regen over 21.5s (100 + 246.175)",
        346..=346,
    ));

    // 2. Manta illusion inherits +30 INT (423 + 360 = 783 max mana)!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_ctrl2 = s.illusion(ctrl, 1);
    let ill_lion = s.illusion(lion, 0);
    let ill_lion2 = s.illusion(lion, 1);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_mana.assert_eq(783);
    s.hero(ctrl).destroy(ill_ctrl);
    s.hero(ctrl).destroy(ill_ctrl2);
    s.hero(lion).destroy(ill_lion);
    s.hero(lion).destroy(ill_lion2);

    // 3. Linken's Sphere blocks Hex; Lotus Orb reflects Hex onto Lion:
    //    foe (0 MS items) drops to exact 140 MS; Lion (Manta +6%) drops to 140 * 1.06 = 148.4 (742/5)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_sheepstick", foe)
        .until_cast();
    s.observe(foe).hexed.assert_false();

    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(lion)
        .use_item_on("item_sheepstick", foe)
        .until_cast();
    s.observe(foe).hexed.assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(140));
    s.observe(lion).hexed.assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(742, 5)); // 140 * 1.06 = 148.4
    s.advance(3.2.s()); // wait for both hexes to expire

    // 4. Silenced CAN cast Sheepstick; backpack ticks 20s CD at 0.5x (4s -> ~18s left); Muted CANNOT!
    s.hero(lion)
        .refresh_hero(true, true)
        .control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_sheepstick", foe)
        .until_cast();
    s.observe(foe).hexed.assert_true();
    s.hero(lion).backpack("item_sheepstick", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_sheepstick")
        .cooldown
        .assert_in(Interval::data(
            "Backpack ticks Sheepstick 20s CD at 0.5x (4s -> ~18s left)",
            17600.ms()..=18200.ms(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>())
        .refresh_hero(true, true)
        .mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_sheepstick", foe)
        .expect_any_rejected();
}
