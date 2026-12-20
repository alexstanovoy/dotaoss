//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Titanic (`item_enhancement_titanic`, Tier 2 level 1 & Tier 3 level 2 neutral enchantment).
//!
//! Build 7029 KV: `ItemIsNeutralPassiveDrop = 1`, `MaxLevel = 2`, `ItemPurchasable = 0`,
//! `ItemSellable = 0`, `base_attack_damage = "10 15"` (`+10%` at T2 L1, `+15%` at T3 L2),
//! `status_resistance = "11 13"` (`+11%` at T2 L1, `+13%` at T3 L2), `attack_speed = -9`
//! (`-9%` multiplicative total AS at both levels).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

/// Titanic scales from Level 1 (Tier 2: `+10%` base attack damage, `+11%` status resistance,
/// `-9%` AS) to Level 2 (Tier 3: `+15%` base attack damage, `+13%` status resistance, `-9%` AS),
/// ignores Break/Mute, and reduces stun duration accurately at both tiers.
#[test]
fn enhancement_titanic_tier2_vs_tier3_base_damage_status_resist_and_ignores_break() {
    // L1 Mars base avg dmg = 53 (49..=57 -> base avg 53).
    // Note: +10% of 53 = +5.3 (58); +15% of 53 = +7.95 (60..=61).
    // Even sharper: L1 Mars + 2x Reaver (+50 STR -> base avg dmg = 53 + 50 = 103) vs bonus dmg
    // Claymore (+20 bonus dmg, NOT scaled by base_attack_damage!):
    //   - Tier 2 (L1, +10% base): 103 * 1.10 = 113.3 + 20 = 133!
    //   - Tier 3 (L2, +15% base): 103 * 1.15 = 118.45 + 20 = 138!
    // Status resistance on a 4.0s stun:
    //   - Tier 2 (L1, 11% SR): 4.0 * 0.89 = 3.56s -> STILL stunned at 3.35s, FREE by 3.75s!
    //   - Tier 3 (L2, 13% SR): 4.0 * 0.87 = 3.48s -> STILL stunned at 3.25s, FREE by 3.65s!
    let (mut s, [mars_t2, mars_t3, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(2, "item_brick", Some(item("item_enhancement_titanic"))),
        Seat::rad(HeroId::MARS)
            .east(-200)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_titanic")),
            ),
        Seat::dire(HeroId::PUDGE).east(400).item("item_sheepstick"),
    ])
    .passive()
    .build();

    // 1. Exact base_attack_damage scaling (+10% at T2 L1 vs +15% at T3 L2, bonus Claymore unscaled).
    // Mars L1 avg base = 53 + 50 (2x Reaver) = 103:
    //   - T2 L1 (+10%): ~113 + 20 = 132..=134 (floor/round per engine).
    //   - T3 L2 (+15%): ~118 + 20 = 137..=139.
    s.observe(mars_t2).attack_damage.assert_in(Interval::data(
        "Titanic T2 L1: 103 * 1.10 + 20 = 133.3, 132 in dotaoss vs 133 on live (enhancement_titanic_average_attack_damage_scales_the_average_base)",
        132..=133,
    ));
    s.observe(mars_t3).attack_damage.assert_in(Interval::data(
        "Titanic T3 L2: 103 * 1.15 + 20 = 138.45, 137 in dotaoss vs 138 on live (enhancement_titanic_average_attack_damage_scales_the_average_base)",
        137..=138,
    ));

    // Break + Mute do NOT disable Titanic!
    s.hero(mars_t3)
        .control(mars_t3, ControlKind::Break, 2.s())
        .mute(2.s());
    s.advance(100.ms());
    s.observe(mars_t3).broken.assert_true();
    s.observe(mars_t3).attack_damage.assert_in(Interval::data(
        "Titanic T3 L2 under Break/Mute: 137 in dotaoss vs 138 on live (enhancement_titanic_average_attack_damage_scales_the_average_base)",
        137..=138,
    ));
    s.advance(2.1.s());

    // 2. Status resistance on real 2.8s Scythe of Vyse hex (0s cast point, 800 range):
    //   - Tier 2 (L1, 11% SR): 2.8 * 0.89 = 2.492s -> hexed at 2.25s, free by 2.65s (< 2.8s)!
    //   - Tier 3 (L2, 13% SR): 2.8 * 0.87 = 2.436s -> hexed at 2.20s, free by 2.60s (< 2.8s)!
    s.hero(foe)
        .use_item_on("item_sheepstick", mars_t2)
        .until_cast();
    s.advance(2.25.s());
    s.observe(mars_t2).hexed.assert_true();
    s.advance(400.ms());
    s.observe(mars_t2).hexed.assert_false();

    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_sheepstick", mars_t3)
        .until_cast();
    s.advance(2.20.s());
    s.observe(mars_t3).hexed.assert_true();
    s.advance(400.ms());
    s.observe(mars_t3).hexed.assert_false();
}

/// On live Dota 7029, Manta illusions do NOT inherit Titanic's `+15%` base damage bonus
/// (dealing `29..=32` dmg on 3.5-armor Lina with Mars + Manta + 2x Reaver), whereas `dotaoss`
/// applies `+15%` to illusions (`34..=37` dmg).
#[test]
#[ignore = "pv3 RED: a Manta illusion of Titanic T3 Mars + 2x Reaver hits 3.5-armor Lina for damage_taken.__attack__ 32 on live 7029 (29..=32 without Titanic); dotaoss lets the illusion inherit Titanic's +15% base damage (36)"]
fn enhancement_titanic_manta_illusion_does_not_inherit_base_damage_bonus() {
    // L1 Mars + Manta (+10 STR) + 2x Reaver (+50 STR) base roll = 109..=117 (avg 113).
    // Control on real Mars with Titanic T3 (+15%): 113 * 1.15 = 129.95 (129..=131).
    // Melee Manta illusion (33% outgoing) on 3.5-armor ranged Lina (0.82645 mult):
    //   - Without Titanic: 109..=117 * 0.33 * 0.82645 = 29.7..=31.9 (29..=32)!
    //   - With Titanic:    109..=117 * 1.15 * 0.33 * 0.82645 = 34.2..=36.7 (34..=37)!
    let (mut s, [mars, lina]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_manta")
            .item("item_reaver")
            .item("item_reaver")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_titanic")),
            ),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    // Control: real Mars gets +15% base damage from Titanic T3 (113 * 1.15 = 129.95 -> 129..=131).
    s.observe(mars).attack_damage.assert_in(Interval::data(
        "Control: real Mars with Manta + 2x Reaver + Titanic T3 (+15%): 113 * 1.15 = 129.95",
        129..=131,
    ));

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    s.hero(lina).at(arena_east(220));
    let m_hit = s.checkpoint();
    s.unit(ill0).attack(lina).until_hit();
    s.unit(ill0).hold();
    s.observe_damage_since(m_hit, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion without Titanic: 109..=117 * 0.33 * 0.82645 = 29.73..=31.91",
            29..=32,
        ));
}

/// Titanic scales the hero's average base damage: L1 Mars + 2x Reaver (`49..=57` + `50` = `103`
/// average) + Claymore (`+20` bonus, unscaled) reads `103 * 1.10 + 20 = 133.3 -> 133` at Tier 2
/// on live 7029. Without Titanic both engines read `103 + 20 = 123`.
#[test]
#[ignore = "pv3 RED: Titanic T2 on L1 Mars + 2x Reaver + Claymore reads attack_damage 133 on live 7029 (103 * 1.10 + 20 = 133.3; T3 reads 138); dotaoss scales the floored base range and reads 132 (T3: 137)"]
fn enhancement_titanic_average_attack_damage_scales_the_average_base() {
    let (s, [bare, titanic, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore"),
        Seat::rad(HeroId::MARS)
            .east(-200)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(2, "item_brick", Some(item("item_enhancement_titanic"))),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.observe(bare).attack_damage.assert_eq(123);
    s.observe(titanic)
        .attack_damage
        .assert_in(Interval::data("103 * 1.10 + 20 = 133.3", 133..=133));
}
