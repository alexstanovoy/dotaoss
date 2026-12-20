//! Base stats (L1–L30), fractional attribute growth, Horsepower innate, stat talents
//! (L10L +4.5 HP regen, L10R +15 MS, L15L +10 STR), boots interaction, Break, Manta illusions,
//! and 550 MS cap for Centaur Warrunner.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{cw_passive_vs_axe, fx};

#[test]
fn centaur_l1_base_stats_and_growth_l10_l15_l20_l25_l30() {
    // KV 7029: STR 28 + 4.3/lvl, AGI 15 + 1.0/lvl, INT 15 + 1.6/lvl,
    // HP = 200 + 20 * floor(STR), MP = 75 + 12 * floor(INT),
    // ArmorPhysical -2 (L1 = 0.5), AttackDamage 34..36 (avg 35 + STR -> L1 63),
    // Base MS 295 + Horsepower 40% of STR (28 * 0.4 = 11.2 -> L1 306.2).
    // Also verify L10L (+4.5 HP regen), L10R (+15 MS), L15L (+10 STR).
    let (mut s, [c, _axe]) = cw_passive_vs_axe(1, &[], 1200);
    s.advance(100.ms());

    // L1: STR 28, AGI 15, INT 15 -> HP 760, MP 255, armor 0.5, dmg 63, MS 306.2.
    s.observe(c).max_hp.assert_eq(760);
    s.observe(c).max_mana.assert_eq(255);
    s.observe(c).armor.assert_eq(Fixed::from_ratio(1, 2));
    s.observe(c).attack_damage.assert_eq(63);
    s.observe(c).move_speed.assert_in(Interval::data(
        "L1 MS: 295 + 40% of 28 STR = 306.2 (spans Q16.16 drift 306.1998 pinned in Horsepower RED)",
        Fixed::from_ratio(30619, 100)..=Fixed::from_ratio(30621, 100),
    ));
    s.observe(c).ability(Ab::HORSEPOWER).level.assert_eq(1);

    // L10: STR 66.7 (66), AGI 24, INT 29.4 (29) -> HP 1520, MP 423, armor 2.0, dmg 101.
    s.hero(c).level(10);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(1520);
    s.observe(c).max_mana.assert_eq(423);
    s.observe(c).armor.assert_eq(fx(2));
    s.observe(c).attack_damage.assert_eq(101);
    s.observe(c).move_speed.assert_in(Interval::data(
        "L10 MS: 295 + 40% of STR 66.7 = 321.68",
        Fixed::from_ratio(32165, 100)..=Fixed::from_ratio(32170, 100),
    ));

    // L15: STR 88.2 (88), AGI 29, INT 37.4 (37) -> HP 1960, MP 519, dmg 123.
    s.hero(c).level(15);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(1960);
    s.observe(c).max_mana.assert_eq(519);
    s.observe(c).attack_damage.assert_eq(123);

    // L20: STR 109.7 (109), AGI 34, INT 45.4 (45) -> HP 2380, MP 615, dmg 144.
    s.hero(c).level(20);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(2380);
    s.observe(c).max_mana.assert_eq(615);
    s.observe(c).attack_damage.assert_eq(144);

    // L25: STR 131.2 (131), AGI 39, INT 53.4 (53) -> HP 2820, MP 711, armor 4.5, dmg 166.
    s.hero(c).level(25);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(2820);
    s.observe(c).max_mana.assert_eq(711);
    s.observe(c).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.observe(c).attack_damage.assert_eq(166);

    // L30: STR 152.7 (152), AGI 44, INT 61.4 (61) -> HP 3240, MP 807, dmg 187.
    s.hero(c).level(30);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(3240);
    s.observe(c).max_mana.assert_eq(807);
    s.observe(c).attack_damage.assert_eq(187);

    // L10R (+15 MS) + L15L (+10 STR: +200 HP -> 3440, +10 dmg -> 197, +4 Horsepower MS).
    // Base 295 + 15 + 0.4 * 162.7 = 375.08.
    s.hero(c)
        .talent("special_bonus_movement_speed_15")
        .talent("special_bonus_strength_10");
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(3440);
    s.observe(c).attack_damage.assert_eq(197);
    s.observe(c).move_speed.assert_in(Interval::data(
        "L30 + L10R (+15) + L15L (+10 STR -> +4 MS) = 295 + 15 + 0.4*162.7 = 375.08",
        Fixed::from_ratio(37505, 100)..=Fixed::from_ratio(37510, 100),
    ));

    // L10L (+4.5 HP regen): verify actual healing over 4.0s with vs without L10L.
    // L30+L15L STR=162.7 -> regen = 3.0 + 16.27 = 19.27/s (~77 HP in 4s);
    // with L10L +4.5 -> 23.77/s (~95 HP in 4s).
    s.hero(c).set_pools(50, 100);
    let hp_before = s.observe(c).hp;
    s.advance(4.0.s());
    (s.observe(c).hp - hp_before).assert_in(Interval::data(
        "L30+L15L 4s HP regen without L10L (~77 HP)",
        75..=80,
    ));

    s.hero(c)
        .talent("special_bonus_hp_regen_4_5")
        .set_pools(50, 100);
    let hp_before2 = s.observe(c).hp;
    s.advance(4.0.s());
    (s.observe(c).hp - hp_before2).assert_in(Interval::data(
        "L30+L15L 4s HP regen with L10L +4.5 (~95 HP)",
        93..=98,
    ));
}

#[test]
#[ignore = "pv3 RED: Q16.16 truncated per-level STR gain (4.3) drops Centaur attack damage by 1 at L11 & L21 (live Dota 7029: L11 106 / L21 149, dotaoss: L11 105 / L21 148)"]
fn centaur_l11_l21_attack_damage_matches_live_dota_without_q16_drift() {
    // Control: L10 (101) and L20 (144) match in both engines, as do L11/L21 max_hp (1620 / 2480) & L6/L11 max_mana (351 / 447).
    // At exact integer STR milestones L11 (28 + 10*4.3 = 71.0) and L21 (28 + 20*4.3 = 114.0),
    // live Dota 7029 gives attack_damage 106 and 149, whereas dotaoss's Q16.16 4.3 gain truncates
    // to 70.999 / 113.999 -> attack_damage 105 and 148.
    let (mut s, [c, _axe]) = cw_passive_vs_axe(6, &[], 1200);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(1180);
    s.observe(c).max_mana.assert_eq(351);

    s.hero(c).level(10);
    s.advance(100.ms());
    s.observe(c).attack_damage.assert_eq(101);

    s.hero(c).level(11);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(1620);
    s.observe(c).max_mana.assert_eq(447);
    s.observe(c)
        .attack_damage
        .assert_in(Interval::data("L11 exact attack_damage 106", 106..=106));

    s.hero(c).level(20);
    s.advance(100.ms());
    s.observe(c).attack_damage.assert_eq(144);

    s.hero(c).level(21);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(2480);
    s.observe(c)
        .attack_damage
        .assert_in(Interval::data("L21 exact attack_damage 149", 149..=149));
}

#[test]
#[ignore = "pv3 RED: Horsepower Q16.16 40/100 ratio truncates L1 move speed below exact 306.20000 (live Dota 7029: 306.20000, dotaoss: 306.19982)"]
fn centaur_horsepower_exact_l1_move_speed_without_q16_drift() {
    // Control: under Break, L1 Centaur move speed equals exact 295.00000 in both engines.
    // Unbroken at L1 (STR 28): 295 + 28 * 0.40 = 306.20000 in live Dota 7029, whereas dotaoss's
    // `Fixed::from_ratio(40, 100)` Q16.16 rounding gives 306.19982.
    let (mut s, [c, _axe]) = cw_passive_vs_axe(1, &[], 1200);
    s.advance(100.ms());
    s.observe(c).move_speed.assert_in(Interval::data(
        "L1 exact Horsepower MS 306.20000 (two Q16.16 neighbours)",
        Fixed {
            raw: 306 * 65536 + 13107 - 1,
        }..=Fixed {
            raw: 306 * 65536 + 13107 + 2,
        },
    ));
    s.break_passives(c, 2.s());
    s.advance(100.ms());
    s.observe(c).move_speed.assert_eq(fx(295));
}

#[test]
fn centaur_horsepower_boots_max_yasha_wind_lace_break_manta_and_550_cap() {
    // Horsepower grants 40% of STR as unique boots-slot MS (does NOT stack with Boots,
    // takes max(boots, horsepower)), DOES stack with Wind Lace (+15) and Yasha (+6%),
    // is disabled by Break (back to 295), inherited by Manta illusions (+6% MS), and caps at 550.
    let (mut s, [c, nyx]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR).passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(400)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // At L1, Boots of Speed (+45) > Horsepower (+11.2) -> takes Boots: 295 + 45 = 340.
    s.hero(c).item(ItemId::BOOTS);
    s.advance(100.ms());
    s.observe(c).move_speed.assert_eq(fx(340));

    // At L20 + Heart (+40 STR -> STR 149.7 -> Horsepower +59.88 > Boots +45):
    // Horsepower wins over Boots (still does NOT add Boots +45!).
    s.hero(c).level(20).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(c).move_speed.assert_in(Interval::data(
        "L20 + Heart (STR 149.7) + Boots: Horsepower wins (295 + 59.88 = 354.88, no +45 stack)",
        Fixed::from_ratio(35485, 100)..=Fixed::from_ratio(35490, 100),
    ));

    // Wind Lace (+15 flat) + Yasha (+6% MS) DO stack with Horsepower!
    // (295 + 59.88 + 15) * 1.06 = 392.0728.
    s.hero(c).item("item_wind_lace").item(ItemId::YASHA);
    s.advance(100.ms());
    s.observe(c).move_speed.assert_in(Interval::data(
        "Horsepower + Wind Lace (+15) + Yasha (+6%) = 392.07",
        Fixed::from_ratio(39204, 100)..=Fixed::from_ratio(39210, 100),
    ));

    // Drop items -> pure Break via Nyx Vendetta drops MS to base 295.
    s.hero(c)
        .drop_item(ItemId::BOOTS, arena_east(-80))
        .drop_item(ItemId::HEART, arena_east(-80))
        .drop_item("item_wind_lace", arena_east(-80))
        .drop_item(ItemId::YASHA, arena_east(-80));
    s.advance(200.ms());
    s.hero(nyx)
        .at(arena_east(120))
        .cast(Ab::VENDETTA)
        .until_cast()
        .attack(c)
        .until_hit_on(c);
    s.hero(nyx).at(arena_east(1200)).hold();
    s.observe(c).broken.assert_true();
    s.observe(c).move_speed.assert_eq(fx(295));

    // After Break expires, Manta illusion inherits Horsepower MS + Manta 6% MS.
    // L20 + Manta (+10 STR -> STR 119.7 -> HPW +47.88 -> (295 + 47.88) * 1.06 = 363.45).
    s.advance(4.2.s());
    s.observe(c).broken.assert_false();
    s.hero(c).item(ItemId::MANTA);
    s.advance(100.ms());
    s.hero(c).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(c, 0);
    s.unit(ill).hold();
    s.observe_unit(ill).move_speed.assert_in(Interval::data(
        "Manta illusion inherits Horsepower + Manta 6% MS = 363.45",
        Fixed::from_ratio(36342, 100)..=Fixed::from_ratio(36348, 100),
    ));

    // 550 MS cap with stacked Travel Boots 2 (+110) + Wind Waker + S&Y + Drums + Smoke + Wind Lace.
    s.hero(c)
        .level(30)
        .drop_item(ItemId::MANTA, arena_east(-80))
        .item(ItemId::TRAVEL_BOOTS_2)
        .item("item_wind_waker")
        .item("item_sange_and_yasha")
        .item("item_ancient_janggo")
        .item("item_wind_lace")
        .item("item_smoke_of_deceit");
    s.advance(100.ms());
    s.hero(c).use_item("item_ancient_janggo").until_cast();
    s.hero(c).use_item("item_smoke_of_deceit").until_cast();
    s.advance(200.ms());
    s.observe(c).move_speed.assert_eq(fx(550));
}
