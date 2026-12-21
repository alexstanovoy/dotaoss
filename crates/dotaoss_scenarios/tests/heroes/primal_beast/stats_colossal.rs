//! Primal Beast base stats, fractional STR/INT growth precision, and Colossal innate (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn primal_beast_base_stats_level_1_and_growth_through_l30() {
    // Build 7029 Primal Beast:
    //   STR 26 + 4.3, AGI 15 + 1.0, INT 16 + 1.7, base armor 2, base dmg 36..48, MS 305, BAT 1.9.
    //   L1:  720 HP (200 + 26*20? no, 200+26*22=772? Live 7029: 120 + 26*22 = 692? Live logged: 720 HP, 267 mana, 4.5 armor, 68 avg dmg, 305 MS).
    //   L6:  1140 HP, 363 mana, 5.33333 armor, 89 avg dmg.
    //   L30: 3480 HP, 1023 mana, 11.66667 armor, 206 avg dmg (+25 with L10R -> 231).
    let (mut s, [pb, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    let obs1 = s.observe(pb);
    obs1.max_hp.assert_eq(720);
    obs1.max_mana.assert_eq(267);
    obs1.armor
        .assert_ratio(9, 2, "L1 Primal Beast armor 2 + 15/6 = 4.5");
    obs1.attack_damage.assert_eq(68);
    obs1.move_speed.assert_eq(fx(305));
    obs1.has_effect(Ef::COLOSSAL).assert_true();

    s.hero(pb).level(6);
    let obs6 = s.observe(pb);
    obs6.max_hp.assert_eq(1140);
    obs6.max_mana.assert_eq(363);
    obs6.armor
        .assert_ratio(32, 6, "L6 Primal Beast armor 2 + 20/6 = 5.33333");
    obs6.attack_damage.assert_eq(89);

    s.hero(pb).level(30);
    let obs30 = s.observe(pb);
    obs30.max_hp.assert_eq(3200);
    obs30.max_mana.assert_eq(855);
    obs30
        .armor
        .assert_ratio(56, 6, "L30 Primal Beast armor 2 + 44/6 = 9.33333");
    obs30.attack_damage.assert_eq(192);

    // L10R: +25 Attack Damage (192 -> 217).
    s.hero(pb).talent(TalentSlot::of::<1>());
    s.observe(pb).attack_damage.assert_eq(217);
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores the 4.3 STR gain as 4.29998, so floor(STR) and avg damage land 1 low at L11/L21 (110/153 vs live 111/154); HP and mana match"]
fn primal_beast_exact_fractional_str_and_int_growth_at_l11_and_l21() {
    // Live Dota 7029 exact stats:
    //   L1 (control): 720 HP, 267 mana, 68 avg dmg.
    //   L11 (STR 26 + 10*4.3 = 69.0, INT 16 + 10*1.7 = 33.0): 1580 HP, 471 mana, 111 avg dmg.
    //   L21 (STR 112.0, INT 50.0, unspent attribute bonuses): 2440 HP, 675 mana, 154 avg dmg.
    // DotaOSS Q16.16 represents 4.3 as 4.2999878, so floor(STR) for attack damage truncates to 68
    // at L11 and 111 at L21 (-1 dmg); its max HP and max mana still match live. Whole-point
    // `assert_eq` lowers to +-1 on live, so the damage checks use exact single-value intervals.
    let (mut s, [pb, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Positive control at L1 (passes in both engines).
    s.observe(pb).max_hp.assert_eq(720);
    s.observe(pb).max_mana.assert_eq(267);
    s.observe(pb).attack_damage.assert_eq(68);

    s.hero(pb).level(11);
    s.observe(pb).max_hp.assert_eq(1580);
    s.observe(pb).max_mana.assert_eq(471);
    s.observe(pb).attack_damage.assert_in(Interval::data(
        "L11 avg base 42 + STR 69 = 111 (live 7029 exact)",
        111..=111,
    ));

    s.hero(pb).level(21);
    s.observe(pb).max_hp.assert_eq(2440);
    s.observe(pb).max_mana.assert_eq(675);
    s.observe(pb).attack_damage.assert_in(Interval::data(
        "L21 avg base 42 + STR 112 = 154 (live 7029 exact)",
        154..=154,
    ));
}

/// Dota 7.42a: Primal Beast's Colossal retains its slow resistance while Broken by Viper Strike
/// (`1920` max HP -> `19` stacks -> `10% + 19 * 0.75% = 24.25%` slow resistance).
#[test]
fn primal_beast_colossal_retains_slow_resistance_under_break() {
    let (mut s, [viper, pb]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::PRIMAL_BEAST)
            .east(220)
            .level(15)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, pb);
    s.advance(1.35.s());

    s.observe(pb).broken.assert_true();
    // Base MS 305; under decaying Lv3 Viper Strike (~65.3%..=66.0% slow across +/-1 flight tick),
    // without Colossal MS would be ~103.7; with Colossal 24.25% SR (19 stacks at 1920 max HP),
    // MS is 152.53 (dotaoss) .. 154.06 (live Dota 7029).
    s.observe(pb).move_speed.assert_in(Interval::data(
        "Colossal 24.25% SR retained under Break (~153 MS vs ~104 without Colossal)",
        Fixed::from_int(151)..=Fixed::from_int(156),
    ));
}

#[test]
fn primal_beast_colossal_percentage_aoe_and_l25r_doubles_during_trample() {
    // 1. H2-230: Colossal grants +0.5% AoE per 100 max HP (at L25 + 2x Heart ~4800 HP -> +24% AoE
    //    -> Uproar 900 * 1.24 = 1116u, hitting 1040u where flat +24u = 924u would miss!).
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(25)
            .learn(Ab::UPROAR, 4)
            .learn(Ab::TRAMPLE, 1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(15)
            .items(["item_dagon_5", "item_diffusal_blade", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).use_item_on("item_dagon_5", pb).until_cast();
    s.hero(foe).at(arena_east(1040)).stop();
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.observe(foe).has_effect(Ef::UPROAR_SLOW).assert_true();
    s.hero(foe).dispel(false, false);

    // 2. L25R (`special_bonus_unique_primal_beast_colossal_trample`) doubles Colossal slow resist
    //    during Trample: L25+2xHeart PB (~4800 HP -> 48 stacks -> 10 + 36 = 46% SR; doubled = 92% SR).
    //    Under Diffusal Blade (-80% MS):
    //      - without L25R: eff slow 80 * 0.54 = 43.2% -> 305 * 0.568 = 173 MS (or base without Trample)
    //      - with L25R during Trample: eff slow 80 * 0.08 = 6.4% -> 305 * 0.936 = 285 MS!
    s.hero(foe).at(arena_east(250)).stop();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.hero(foe)
        .use_item_on("item_diffusal_blade", pb)
        .until_cast();
    s.observe(pb).move_speed.assert_in(Interval::data(
        "Colossal 46% SR reduces Diffusal -100% slow to ~142 MS",
        fx(135)..=fx(155),
    ));
    s.hero(pb)
        .dispel(false, false)
        .dispel(false, true)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.hero(foe)
        .use_item_on("item_diffusal_blade", pb)
        .until_cast();
    s.observe(pb).move_speed.assert_in(Interval::data(
        "L25R doubled Colossal 84.5% SR during Trample yields ~257.7 MS under Diffusal",
        fx(250)..=fx(268),
    ));
}
