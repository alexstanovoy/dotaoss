//! Phantom Assassin base stats, per-level growth, and Immaterial behavioral evasion (build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, pa_passive_vs};

#[test]
fn phantom_assassin_base_stats_level_1_and_growth_through_l30() {
    // Build 7029: AGI primary, STR 19 (+2.2), AGI 22 (+3.4), INT 15 (+1.7), base armor 1.0,
    // damage 35..=37 (+22 AGI -> 57..=59, avg 58), MS 310, attack range 150,
    // HP 200 + 19*20 = 580, Mana 75 + 15*12 = 255, Blur Innate L1.
    let (mut s, [pa, _]) = pa_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(pa).max_hp.assert_eq(580);
    s.observe(pa).max_mana.assert_eq(255);
    s.observe(pa).move_speed.assert_eq(fx(310));
    s.observe(pa).attack_damage.assert_eq(58);
    s.observe(pa)
        .armor
        .assert_ratio(28, 6, "L1 PA armor 1 + 22/6");
    s.observe(pa).ability(Ab::BLUR).level.assert_eq(1);
    s.observe(pa).ability(Ab::IMMATERIAL).level.assert_eq(0);

    // Level 2: STR 21.2 (21 -> 620 HP), AGI 25.4 (25 -> avg 61), INT 16.7 (16 -> 267 mana).
    s.hero(pa).level(2);
    s.observe(pa).max_hp.assert_eq(620);
    s.observe(pa).max_mana.assert_eq(267);
    s.observe(pa).attack_damage.assert_eq(61);

    // Level 10: STR 19+19.8=38.8 (38 -> 960 HP), AGI 22+30.6=52.6 (52 -> avg 88), INT 15+15.3=30.3 (30 -> 435 mana).
    s.hero(pa).level(10);
    s.observe(pa).max_hp.assert_eq(960);
    s.observe(pa).max_mana.assert_eq(435);
    s.observe(pa).attack_damage.assert_eq(88);

    // Level 25: STR 19+52.8=71.8 (71 -> 1620 HP), AGI 22+81.6=103.6 (103 -> avg 139), INT 15+40.8=55.8 (55 -> 735 mana).
    s.hero(pa).level(25);
    s.observe(pa).max_hp.assert_eq(1620);
    s.observe(pa).max_mana.assert_eq(735);
    s.observe(pa).attack_damage.assert_eq(139);

    // Level 30: STR 19+63.8=82.8 (82 -> 1840 HP), AGI 22+98.6=120.6 (120 -> avg 156), INT 15+49.3=64.3 (64 -> 843 mana).
    s.hero(pa).level(30);
    s.observe(pa).max_hp.assert_eq(1840);
    s.observe(pa).max_mana.assert_eq(843);
    s.observe(pa).attack_damage.assert_eq(156);
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores the 3.4 AGI gain as 3.39999, so floor(AGI) and armor land low at L6/L11/L21 (74/91/125 dmg vs live 75/92/126; armor 7.4999847/10.333313/15.999969 vs live 7.5000010/10.333336/16.000004)"]
fn phantom_assassin_exact_fractional_growth_at_l6_l11_and_l21() {
    // STR +2.2/lvl hits exact integers at L6 (30 -> 800 HP), L11 (41 -> 1020 HP), L21 (63 -> 1460 HP).
    // AGI +3.4/lvl hits exact integers at L6 (39 -> avg 75, armor 7.5), L11 (56 -> avg 92, armor 62/6),
    // and L21 (90 -> avg 126, armor 16.0).
    // INT +1.7/lvl hits exact integers at L11 (32 -> 459 mana) and L21 (49 -> 663 mana).
    // Live 7029 float32 AGI never drops below the integer here (39.0000038, 56.0000114, 90.0000229),
    // while dotaoss lands below it. Whole-point and armor `assert_eq` windows on live would also
    // accept dotaoss's values, so damage uses exact single-value intervals and armor brackets the
    // measured live float32 value by its two Q16.16 neighbours.
    let (mut s, [pa, _]) = pa_passive_vs(HeroId::LION, 900, 1, &[]);
    // Positive control at L1 (passes in both engines).
    s.observe(pa).max_hp.assert_eq(580);
    s.observe(pa).attack_damage.assert_eq(58);

    s.hero(pa).level(6);
    s.observe(pa).max_hp.assert_eq(800);
    s.observe(pa)
        .attack_damage
        .assert_in(Interval::data("L6 avg base 36 + AGI 39 = 75", 75..=75));
    s.observe(pa).armor.assert_in(Interval::data(
        "L6 armor 1 + 39/6 = 7.5: live float32 7.5000010 between Q16.16 491520 and 491521",
        Fixed::from_raw(491_520)..=Fixed::from_raw(491_521),
    ));

    s.hero(pa).level(11);
    s.observe(pa).max_hp.assert_eq(1020);
    s.observe(pa).max_mana.assert_eq(459);
    s.observe(pa)
        .attack_damage
        .assert_in(Interval::data("L11 avg base 36 + AGI 56 = 92", 92..=92));
    s.observe(pa).armor.assert_in(Interval::data(
        "L11 armor 1 + 56/6: live float32 10.3333359 between Q16.16 677205 and 677206",
        Fixed::from_raw(677_205)..=Fixed::from_raw(677_206),
    ));

    s.hero(pa).level(21);
    s.observe(pa).max_hp.assert_eq(1460);
    s.observe(pa).max_mana.assert_eq(663);
    s.observe(pa)
        .attack_damage
        .assert_in(Interval::data("L21 avg base 36 + AGI 90 = 126", 126..=126));
    s.observe(pa).armor.assert_in(Interval::data(
        "L21 armor 1 + 90/6 = 16: live float32 16.0000038 between Q16.16 1048576 and 1048577",
        Fixed::from_raw(1_048_576)..=Fixed::from_raw(1_048_577),
    ));
}

#[test]
fn phantom_assassin_immaterial_evasion_break_and_bloodthorn_true_strike() {
    // Build 7029 Immaterial: R4 50% + L15R +15% = 65%, stacked with Butterfly (35%) = 77.25%.
    // Break disables Immaterial evasion; Bloodthorn Active True Strike pierces evasion completely.
    let (mut s, [pa, sniper]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(15)
            .learn(Ab::IMMATERIAL, 4)
            .talent(TalentSlot::of::<3>())
            .items([ItemId::BUTTERFLY, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(350)
            .level(15)
            .items(["item_hyperstone", "item_hyperstone", "item_bloodthorn"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Break disables Immaterial (only 35% Butterfly remains -> high attack damage over 3s).
    s.break_passives(pa, 3.5.s());
    let m_brk = s.checkpoint();
    s.hero(sniper).attack(pa);
    s.advance(3.0.s());
    s.hero(sniper).stop();
    s.observe_damage_since(m_brk, pa)
        .by_attack()
        .assert_in(Interval::data(
            "Broken PA takes consistent attack damage (Immaterial disabled)",
            120..=1500,
        ));
    s.wait_status_end(pa, StatusFlags::BROKEN);

    // 2. Bloodthorn Active True Strike lands attacks reliably through 77.25% evasion.
    s.hero(sniper)
        .use_item_on("item_bloodthorn", pa)
        .until_cast();
    let m_ts = s.checkpoint();
    s.hero(sniper).attack(pa);
    s.advance(3.0.s());
    s.hero(sniper).stop();
    s.observe_damage_since(m_ts, pa)
        .by_attack()
        .assert_in(Interval::data(
            "Bloodthorn True Strike pierces 77.25% evasion cleanly",
            300..=2500,
        ));
}
