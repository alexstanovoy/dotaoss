//! Comprehensive parity scenarios for Greedy (`item_enhancement_greedy`, Tier 3 neutral
//! enchantment, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 3 (`30:00`, `global`, L1, craft cost `10`
//! Madstone), `PASSIVE`, `bonus_gpm = 80`, `bonus_mana = 200`, `bonus_damage = -70`,
//! `ItemInitialCharges = 750`.

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_greedy_plus_200_mana_minus_70_damage_negative_zero_hit_break_and_mute() {
    // 1) L1 Tidehunter (no damage innate): base max_mana 315, base dmg 53.
    //    + Manta (+10 STR -> +10 dmg, +10 INT -> +120 mana) + Demon Edge (+40) + Greedy (+200 mana, -70 dmg):
    //    max_mana = 315 + 120 + 200 = 635; attack_damage = 53 + 10 + 40 - 70 = 33!
    // 2) L1 Lion: base max_mana 303, base dmg 51. + Greedy (+200 mana, -70 dmg):
    //    max_mana = 503; reported attack_damage = 51 - 70 = -19; actual landed hit deals 0 damage!
    let (mut s, [tide, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_demon_edge", "item_manta"])
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_greedy")),
            ),
        Seat::rad(HeroId::LION).east(-120).neutral(
            3,
            "item_idol_of_screeauk",
            Some(item("item_enhancement_greedy")),
        ),
        Seat::dire(HeroId::LINA).east(140),
    ])
    .passive()
    .build();

    // Tidehunter: max_mana = 635, attack_damage = 33 (53 + 10 + 40 - 70).
    s.observe(tide).max_mana.assert_eq(635);
    s.observe(tide)
        .attack_damage
        .assert_in(Interval::data("Tide 53 + 10 + 40 - 70 = 33", 30..=36));

    // L1 Lion: max_mana = 503, attack_damage = -19 (51 - 70)!
    s.observe(lion).max_mana.assert_eq(503);
    s.observe(lion)
        .attack_damage
        .assert_in(Interval::data("Lion 51 - 70 = -19", -22..=-16));

    // Break & Mute do NOT disable Greedy +200 mana or -70 damage!
    s.hero(tide).break_passives(3.s()).mute(3.s());
    s.advance(100.ms());
    s.observe(tide).max_mana.assert_eq(635);
    s.observe(tide).attack_damage.assert_in(Interval::data(
        "Greedy -70 dmg persists while Broken & Muted",
        30..=36,
    ));

    // Attacking with Lion (51 - 70 = -19 <= 0) deals 0 damage to enemy hero!
    let m_lion = s.checkpoint();
    s.hero(lion).attack(foe);
    s.advance(1.5.s());
    s.hero(lion).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_lion, foe).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Manta illusion ignores item_enhancement_greedy -70 green damage penalty in live Dota 7029 (Tidehunter illusion deals act=17 = 63*0.33*0.826), whereas dotaoss applies kept(illusion, carried.damage) = -30 and only deals 10"]
fn enhancement_greedy_manta_illusion_ignores_minus_70_damage_penalty() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_demon_edge", "item_manta"])
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_greedy")),
            ),
        Seat::dire(HeroId::LINA).east(140),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(tide, 0);
    let illu1 = s.illusion(tide, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());

    let m_illu = s.checkpoint();
    s.unit(illu0).attack(foe).until_hit().stop();
    s.advance(200.ms());
    // Melee Manta illusion deals 33% of its white damage only: Tidehunter 50..=56 + 10 Manta STR =
    // 60..=66, * 0.33 * Lina 3.5 armor (1 - 0.21 / 1.21 = 0.8264) = 16.4..=18.0 per hit.
    s.observe_damage_since(m_illu, foe).assert_in(Interval::data(
        "melee Manta illusion 33% of white 60..=66 vs 3.5 armor (x0.8264), ignoring the -70 green",
        16..=18,
    ));
}
