//! Monkey King base stats, per-level growth, and Mischief / Untransform innate (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, mk_passive_vs};

#[test]
fn monkey_king_base_stats_level_1_and_growth_through_l30() {
    // Build 7029: AGI primary, STR 19 (+2.8), AGI 23 (+3.7), INT 20 (+1.8), base armor 1.0,
    // damage 29..=33 (+23 AGI -> 52..=56, avg 54), MS 300, attack range 300,
    // HP 200 + 19*20 = 580, Mana 75 + 20*12 = 315.
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(mk).max_hp.assert_eq(580);
    s.observe(mk).max_mana.assert_eq(315);
    s.observe(mk).move_speed.assert_eq(fx(300));
    s.observe(mk).attack_damage.assert_eq(54);
    s.observe(mk)
        .armor
        .assert_ratio(29, 6, "L1 MK armor 1 + 23/6");
    s.observe(mk).ability(Ab::MISCHIEF).level.assert_eq(1);
    s.observe(mk)
        .ability(Ab::BOUNDLESS_STRIKE)
        .level
        .assert_eq(0);

    // Level 2: STR 21.8 (21 -> 620 HP), AGI 26.7 (26 -> avg dmg 57), INT 21.8 (21 -> 327 mana).
    s.hero(mk).level(2);
    s.observe(mk).max_hp.assert_eq(620);
    s.observe(mk).max_mana.assert_eq(327);
    s.observe(mk).attack_damage.assert_eq(57);

    // Level 10: STR 19+25.2=44.2 (44 -> 1080 HP), AGI 23+33.3=56.3 (56 -> avg 87), INT 20+16.2=36.2 (36 -> 507 mana).
    s.hero(mk).level(10);
    s.observe(mk).max_hp.assert_eq(1080);
    s.observe(mk).max_mana.assert_eq(507);
    s.observe(mk).attack_damage.assert_eq(87);

    // Level 25: STR 19+67.2=86.2 (86 -> 1920 HP), AGI 23+88.8=111.8 (111 -> avg 142), INT 20+43.2=63.2 (63 -> 831 mana).
    s.hero(mk).level(25);
    s.observe(mk).max_hp.assert_eq(1920);
    s.observe(mk).max_mana.assert_eq(831);
    s.observe(mk).attack_damage.assert_eq(142);

    // Level 30: STR 19+81.2=100.2 (100 -> 2200 HP), AGI 23+107.3=130.3 (130 -> avg 161), INT 20+52.2=72.2 (72 -> 939 mana).
    s.hero(mk).level(30);
    s.observe(mk).max_hp.assert_eq(2200);
    s.observe(mk).max_mana.assert_eq(939);
    s.observe(mk).attack_damage.assert_eq(161);
}

#[test]
fn monkey_king_exact_fractional_growth_at_l6_l11_and_l21() {
    // STR +2.8/lvl hits exact integers at L6 (33 -> 860 HP), L11 (47 -> 1140 HP), L21 (75 -> 1700 HP).
    // AGI +3.7/lvl hits exact integers at L11 (60 -> avg 91, armor 11.0) and L21 (97 -> armor 103/6).
    // Whole-point `assert_eq` lowers to +-1 on live, so the L11 damage check, where live's float32
    // AGI of 60.0000076 agrees, uses an exact single-value interval.
    // INT +1.8/lvl hits exact integers at L6 (29 -> 423 mana), L11 (38 -> 531 mana), L21 (56 -> 747 mana).
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 900, 1, &[]);
    // Positive control at L1 (passes in both engines).
    s.observe(mk).max_hp.assert_eq(580);
    s.observe(mk).attack_damage.assert_eq(54);

    s.hero(mk).level(6);
    s.observe(mk).max_hp.assert_eq(860);
    s.observe(mk).max_mana.assert_eq(423);
    s.observe(mk).attack_damage.assert_eq(72);

    s.hero(mk).level(11);
    s.observe(mk).max_hp.assert_eq(1140);
    s.observe(mk).max_mana.assert_eq(531);
    s.observe(mk).attack_damage.assert_in(Interval::data(
        "L11 avg base 31 + floor(AGI 60.0000076) = 91 (live 7029 exact)",
        91..=91,
    ));
    s.observe(mk).armor.assert_in(Interval::data(
        "L11 armor 1 + 60/6 = 11: live float32 11.0000019 between Q16.16 720896 and 720897",
        Fixed::from_raw(720_896)..=Fixed::from_raw(720_897),
    ));

    s.hero(mk).level(21);
    s.observe(mk).max_hp.assert_eq(1700);
    s.observe(mk).max_mana.assert_eq(747);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 96.9999847 and loses the
    // point (live 127). The exact decimal is whole: 128.
    s.observe(mk).attack_damage.assert_eq(128);
    s.observe(mk)
        .armor
        .assert_ratio(103, 6, "L21 MK armor 1 + 97/6");
}

#[test]
fn monkey_king_mischief_haste_boots_untransform_and_cooldown_scaling() {
    // Mischief (build 7029): +8% MS (300 -> 324; with Boots 345 -> 372.6),
    // cooldown = 24.5 - 0.5 * hero_level (L1: 24.0s, L10: 19.5s, L20: 14.5s, L30: 9.5s),
    // Untransform ends Mischief immediately.
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 900, 1, &[]);

    // Bare +8% MS: 300 -> 324.
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.observe(mk).move_speed.assert_eq(fx(324));
    s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();
    s.observe(mk)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_false();
    s.observe(mk).move_speed.assert_eq(fx(300));
    s.observe(mk)
        .ability(Ab::MISCHIEF)
        .cooldown
        .assert_in(Interval::data("L1 Mischief 24.0s CD", 23.7.s()..=24.0.s()));

    // With Boots (+45 -> 345): Mischief gives +8% -> 372.6 (3726/10).
    s.hero(mk).item("item_boots").refresh_hero(true, true);
    s.observe(mk).move_speed.assert_eq(fx(345));
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.observe(mk)
        .move_speed
        .assert_ratio(3726, 10, "345 * 1.08 = 372.6");
    s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();

    // Level-based cooldown scaling: L10 = 19.5s, L20 = 14.5s, L30 = 9.5s.
    for (lvl, expected_cd) in [(10, 19.5), (20, 14.5), (30, 9.5)] {
        s.hero(mk).level(lvl).refresh_hero(true, true);
        s.hero(mk)
            .cast(Ab::MISCHIEF)
            .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
        s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();
        s.observe(mk)
            .ability(Ab::MISCHIEF)
            .cooldown
            .assert_in(Interval::data(
                "Mischief cooldown 24.5 - 0.5*lvl",
                ((expected_cd - 0.35).s())..=(expected_cd.s()),
            ));
    }
}

#[test]
fn monkey_king_mischief_does_not_disjoint_magic_missile() {
    // Live Dota 7029: Mischief grants 0.1s damage immunity only and does NOT disjoint incoming
    // projectiles. Magic Missile launched from 850u away (~0.63s flight) still hits MK after the
    // 0.1s window expires, dealing ~70 magical damage, stunning MK, and breaking Mischief.
    let (mut s, [mk, vs]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(6)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(850)
            .level(6)
            .learn(Ab::MAGIC_MISSILE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, mk).until_cast();
    s.advance(100.ms());
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    // Positive control: Mischief is active (+8% MS -> 324) mid-flight.
    s.observe(mk).move_speed.assert_eq(fx(324));

    s.advance(1.0.s());
    s.observe_damage_since(m, mk)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "R1 Magic Missile 95 vs L6 MK MR (~28.6%)",
            64..=74,
        ));
    s.observe(mk).stunned.assert_true();
    s.observe(mk)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_false();
}

#[test]
fn monkey_king_mischief_0_1s_damage_immunity_hex_stun_creep_revert_and_break() {
    // During the 0.1s Mischief window:
    //   - Damage (Dagon) is blocked (0 dmg) and does NOT end Mischief.
    //   - Disables (Lion Hex, Tidehunter Ravage) STILL apply (not invulnerable).
    // After 0.1s expires:
    //   - Enemy damage (Dagon / melee creep) deals damage and reverts Mischief.
    // Break does NOT prevent casting Mischief (active innate).
    let (mut s, [mk, lion, tide]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(350)
            .level(6)
            .learn(Ab::RAVAGE, 1)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    // Ensure Lion is already facing MK (0 turn delay) before casting Mischief so Dagon lands within 0.1s!
    s.hero(lion).move_to(arena_east(160));
    s.advance(150.ms());
    s.hero(lion).stop();

    let m0 = s.checkpoint();
    s.hero(mk).cast(Ab::MISCHIEF);
    s.hero(lion).use_item_on(ItemId::DAGON, mk).until_cast();
    s.observe(mk).invulnerable.assert_false();
    s.observe_damage_since(m0, mk).assert_eq(0);
    s.observe(mk)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_true();

    // Hex still lands during Mischief.
    s.hero(lion).cast_on(Ab::HEX, mk).until_cast();
    s.observe(mk).hexed.assert_true();

    // After 0.1s immunity expires, Dagon deals damage and reverts Mischief.
    s.advance(200.ms());
    s.hero(mk).dispel(true, false);
    let m1 = s.checkpoint();
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, mk)
        .until_cast();
    s.observe_damage_since(m1, mk).assert_in(Interval::data(
        "Dagon 1 400 magic vs L10 MK MR (~29.5%)",
        270..=295,
    ));
    s.observe(mk)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_false();

    // Ravage stuns through Mischief.
    s.hero(mk).refresh_hero(true, true);
    s.hero(tide)
        .at(dotaoss_testkit::arena_offset(120, 120))
        .stop();
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.wait_status(mk, StatusFlags::STUNNED);
    s.hero(mk).dispel(true, false).refresh_hero(true, true);
    s.hero(tide).at(arena_east(900)).stop();

    // Enemy melee creep attack after 0.1s reverts Mischief.
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.advance(200.ms());
    let creep = s.spawn_demo_melee_creep(lion, dotaoss_proto::Team::Dire, arena_east(80));
    s.unit(creep).hold().attack(mk);
    s.wait_effect_end(mk, Ef::MISCHIEF_TRANSFORM);
    s.unit(creep).hold();

    // Break does not prevent casting Mischief.
    s.hero(mk).refresh_hero(true, true);
    s.break_passives(mk, 4.s());
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.observe(mk)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_true();
}

#[test]
fn monkey_king_mischief_cooldown_observable_while_transformed() {
    // Live Dota 7029: casting Mischief immediately puts monkey_king_mischief on cooldown
    // (24.0s at L1) while transformed; Untransform occupies the active slot only visually.
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 900, 1, &[]);
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.observe(mk)
        .ability(Ab::MISCHIEF)
        .cooldown
        .assert_in(Interval::data(
            "L1 Mischief 24.0s CD while transformed",
            23.6.s()..=24.0.s(),
        ));
    // Positive control: after Untransform, Mischief cooldown is visible (~24s).
    s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();
    s.observe(mk)
        .ability(Ab::MISCHIEF)
        .cooldown
        .assert_in(Interval::data(
            "L1 Mischief 24.0s CD after Untransform",
            23.5.s()..=24.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: no dispel ends Mischief"]
fn mischief_ends_with_a_basic_dispel() {
    let (mut s, [king]) = TestServer::arena([Seat::rad(HeroId::MONKEY_KING).level(18)])
        .passive()
        .build();
    s.advance(200.ms());
    s.hero(king).cast(Ab::MISCHIEF).until_cast();
    s.advance(500.ms());
    s.observe(king)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_true();
    s.hero(king).dispel(false, true);
    s.advance(200.ms());
    s.observe(king)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_false();
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

/// Live: four ticks of the aura leave the disguise on, and a blow of 10 magical damage ends it.
#[test]
#[ignore = "pv3 RED: the health Heartstopper Aura takes ends Mischief"]
fn mischief_outlasts_the_health_loss_of_heartstopper_aura() {
    let (mut s, [king, necrophos]) = TestServer::arena([
        rad(HeroId::MONKEY_KING).level(10),
        dire(HeroId::NECROPHOS)
            .level(10)
            .learn(Ab::HEARTSTOPPER_AURA, 4)
            .east(1500),
    ])
    .build();
    s.hero(king).cast(Ab::MISCHIEF).until_cast();
    s.advance(0.5.s());
    let whole = s.observe(king).max_hp.value();
    s.hero(necrophos).at(arena_east(500)).hold();
    s.advance(1.5.s());
    s.observe(king)
        .has_effect(Ef::NECROPHOS_HEARTSTOPPER_AURA)
        .assert_true();
    s.observe(king).hp.assert_lt(whole);
    s.observe(king)
        .has_effect(Ef::MISCHIEF_TRANSFORM)
        .assert_true();
}
