//! Base stats, per-level growth, Blood Magic innate (0 mana, non-lethal HP cost, Break), and L15L Lifesteal (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, huskar_passive_vs};

#[test]
fn huskar_base_stats_level_1_growth_and_blood_magic_zero_mana() {
    // Build 7029: STR primary, STR 22 (+3.4), AGI 10 (+1.8), INT 18 (+0.0),
    // armor 0.0 (10/6 = 5/3), damage 21..=26 (+22 STR -> avg 45.5 -> 45..=46), MS 290,
    // HP 200 + 22*20 = 640, Mana = 0 (Blood Magic innate, even with Energy Booster / Break!).
    let (mut s, [h, _]) = huskar_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(h).max_hp.assert_eq(640);
    s.observe(h).max_mana.assert_eq(0);
    s.observe(h).move_speed.assert_eq(fx(290));
    s.observe(h)
        .attack_damage
        .assert_in(Interval::data("L1 Huskar avg attack damage 45.5", 45..=46));
    s.observe(h)
        .armor
        .assert_ratio(5, 3, "L1 Huskar armor 10/6");
    s.observe(h).ability(Ab::BLOOD_MAGIC).level.assert_eq(1);

    // Energy Booster (+250 mana) and Break still leave Huskar at 0 max_mana!
    s.hero(h).item("item_energy_booster");
    s.observe(h).max_mana.assert_eq(0);
    s.hero(h).break_passives(2.s());
    s.observe(h).max_mana.assert_eq(0);
    s.advance(2.2.s());

    // Level 2: STR 25.4 (floor 25 -> 700 HP), AGI 11.8 (11.8/6), max_mana still 0.
    s.hero(h).level(2);
    s.observe(h).max_hp.assert_eq(700);
    s.observe(h).max_mana.assert_eq(0);

    // Level 30: STR 22 + 29*3.4 = 120.6 (floor 120 -> 2600 HP), max_mana still 0.
    s.hero(h).level(30);
    s.observe(h).max_hp.assert_eq(2600);
    s.observe(h).max_mana.assert_eq(0);
}

#[test]
fn huskar_exact_integer_growth_at_l6_l11_and_l21() {
    // STR = 22 + 3.4*(L-1): L6 = 39.0 (980 HP), L11 = 56.0 (1320 HP), L21 = 90.0 (2000 HP).
    // Attack damage 21..=26 + STR, averaged and truncated like the L1 control (45.5 -> 45):
    // L6 62.5 -> 62, L11 79.5 -> 79, L21 113.5 -> 113 (exact: the oracle's whole-point slack would
    // also accept 61/78/112).
    // AGI = 10 + 1.8*(L-1): L6 = 19.0 (19/6 armor), L11 = 28.0 (14/3), L21 = 46.0 (23/3).
    let (mut s, [h, _]) = huskar_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(h)
        .armor
        .assert_ratio(5, 3, "L1 Huskar armor 10/6 control");

    s.observe(h).attack_damage.assert_eq(45);

    s.hero(h).level(6);
    s.observe(h).max_hp.assert_eq(980);
    s.observe(h).attack_damage.assert_in(Interval::exact(62));
    s.observe(h)
        .armor
        .assert_ratio(19, 6, "L6 Huskar armor 19/6");

    s.hero(h).level(11);
    s.observe(h).max_hp.assert_eq(1320);
    s.observe(h).attack_damage.assert_in(Interval::exact(79));
    s.observe(h)
        .armor
        .assert_ratio(14, 3, "L11 Huskar armor 28/6");

    s.hero(h).level(21);
    s.observe(h).max_hp.assert_eq(2000);
    s.observe(h).attack_damage.assert_in(Interval::exact(113));
    s.observe(h)
        .armor
        .assert_ratio(23, 3, "L21 Huskar armor 46/6");
}

#[test]
fn huskar_blood_magic_item_hp_cost_mr_reduction_and_non_lethal_floor() {
    // Blood Magic converts item mana cost (Dagon L1 = 120 mana) to Magical self-damage
    // (reduced by Huskar's MR -> ~87 on L1 Huskar with 18 INT + Dagon +6 INT -> ~27.4% MR),
    // and is NEVER lethal (survives at >= 1 HP when cast at 10 HP)!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(1)
            .items([ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let hp0 = s.observe(h).hp;
    let m1 = s.checkpoint();
    s.hero(h).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    // Dagon L1 = 400 Magical -> ~293 on L1 Pudge; Huskar self-cost 120 Magical reduced by MR -> ~87 HP drop!
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data("Dagon L1 damage on L1 Pudge", 290..=298));
    (hp0 - s.observe(h).hp).assert_in(Interval::data(
        "Blood Magic Dagon 120 mana -> MR-reduced HP drop",
        83..=90,
    ));

    // At 10 HP, casting Dagon is non-lethal: Huskar stays alive at >= 1 HP!
    s.hero(h).refresh_hero(true, true);
    s.set_hp(h, 10);
    s.hero(h).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe(h).alive.assert_true();
    s.observe(h).hp.assert_in(Interval::data(
        "Blood Magic non-lethal floor at 1..=10 HP",
        1..=10,
    ));
}

#[test]
fn huskar_l15l_lifesteal_12_pct_heals_on_attacks() {
    // L15L (`special_bonus_lifesteal_12`): +12% attack lifesteal!
    // Give Huskar Rapier (+350 dmg -> ~440 dmg per attack on 3-armor L1 Lion -> ~375 post-armor -> ~45 HP lifesteal per hit!).
    // Over 3 attacks with 0 Berserker's Blood regen: without L15L heals ~0, with L15L heals ~135 HP!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control without L15L: 1 attack at 500 HP gains only ~3-5 HP regen.
    s.set_hp(h, 500);
    let hp_before = s.observe(h).hp;
    s.hero(h).attack(foe).until_hit_on(foe);
    s.hero(h).hold();
    (s.observe(h).hp - hp_before).assert_in(Interval::data(
        "Huskar attack without L15L lifesteal",
        0..=12,
    ));

    // Learn L15L (+12% lifesteal): 1 attack (~375 post-armor) lifesteals ~45 HP!
    s.hero(h).talent("special_bonus_lifesteal_12");
    s.set_hp(h, 500);
    let hp_ls = s.observe(h).hp;
    s.hero(h).attack(foe).until_hit_on(foe);
    s.hero(h).hold();
    (s.observe(h).hp - hp_ls).assert_in(Interval::data(
        "Huskar attack with L15L +12% lifesteal",
        36..=58,
    ));
}

const SHADOW_BLADE: &str = "item_invis_sword";

fn assert_shadow_blade_costs_huskar(huskar: Seat, health: Interval<i32>) {
    let (mut s, [huskar, _foe]) = duel(
        huskar.level(18).item(SHADOW_BLADE),
        dire(HeroId::PUDGE, 900),
    );
    let before = s.observe(huskar).hp;
    s.hero(huskar).use_item(SHADOW_BLADE).until_cast();
    (before - s.observe(huskar).hp).assert_in(health);
}

/// Huskar has no mana, so Dezun Bloodrite finds no mana cost to take its health by: Shadow Blade
/// costs him what it costs without the artifact.
#[test]
#[ignore = "pv3 RED: Dezun Bloodrite charges Huskar health for a mana cost he paid in health"]
fn dezun_bloodrite_adds_nothing_to_what_an_item_costs_huskar() {
    assert_shadow_blade_costs_huskar(
        Seat::rad(HeroId::HUSKAR).neutral(4, "item_dezun_bloodrite", None),
        Interval::data("75, less his resistance", 52..=56),
    );
}

/// What Huskar pays in health is the whole mana cost of the item: Kaya and Sange cheapens mana, and
/// he spends none.
#[test]
#[ignore = "pv3 RED: Kaya and Sange cheapens the health Huskar pays for an item"]
fn kaya_and_sange_does_not_cheapen_what_an_item_costs_huskar() {
    assert_shadow_blade_costs_huskar(
        Seat::rad(HeroId::HUSKAR).item("item_kaya_and_sange"),
        Interval::data("75, less his resistance", 49..=56),
    );
}
