//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Butterfly (`item_butterfly`).
//!
//! Build 7029 KV: cost `5000` (`item_eagle` 2800 + `item_talisman_of_evasion` 1300 +
//! `item_quarterstaff` 900, 0-cost auto-combine recipe), passive `bonus_agility = 30`,
//! `bonus_evasion = 30`, `bonus_attack_speed = 30`, `bonus_damage = 30`.

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed};

/// Components (`item_eagle + item_talisman_of_evasion + item_quarterstaff`) auto-combine into
/// Butterfly; grants `+30` AGI (`+5` armor, `+30` dmg on AGI hero), `+30` bonus dmg (`+60` total
/// on AGI hero), `+30` AS, and ignores Mute/Break while dropping on backpack/ground.
#[test]
fn butterfly_auto_combines_grants_stats_stacks_and_ignores_mute_and_break() {
    // L1 Faceless Void (AGI 24, arm 0 -> 4.0, dmg 34..40 + 24 = 58..64 avg 61).
    // L1 Mars (STR 23, AGI 18 -> arm 3.0, dmg 53).
    let (mut s, [fv, mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID),
        Seat::rad(HeroId::MARS).east(150),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.observe(fv).armor.assert_eq(fixed!(4));
    s.observe(fv).attack_damage.assert_eq(61);
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.observe(mars).attack_damage.assert_eq(53);

    // Components auto-combine into Butterfly.
    s.hero(fv)
        .item("item_eagle")
        .item("item_talisman_of_evasion")
        .item("item_quarterstaff");
    s.hero(mars).item("item_butterfly");
    s.advance(100.ms());

    s.observe(fv).item("item_butterfly").has.assert_true();
    s.observe(fv).item("item_eagle").has.assert_false();
    s.observe(fv).armor.assert_eq(fixed!(9));
    // Faceless Void (AGI): +30 AGI + 30 bonus = +60 dmg (121).
    s.observe(fv).attack_damage.assert_eq(121);

    // Mars (STR): +5 armor (8.0), +30 bonus dmg only (83).
    s.observe(mars).armor.assert_eq(fixed!(8));
    s.observe(mars).attack_damage.assert_eq(83);

    // Mute and Break do not strip Butterfly passive stats.
    s.hero(fv).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(fv).muted.assert_true();
    s.observe(fv).broken.assert_true();
    s.observe(fv).armor.assert_eq(fixed!(9));
    s.observe(fv).attack_damage.assert_eq(121);

    // Wait >5s in backpack -> muted 6s, then restored; drop at ARENA_WEST strips stats immediately.
    s.advance(2.1.s());
    s.hero(fv).backpack("item_butterfly", 0);
    s.advance(100.ms());
    s.observe(fv).armor.assert_eq(fixed!(4));
    s.observe(fv).attack_damage.assert_eq(61);
    s.advance(5.5.s());
    s.hero(fv).unbackpack("item_butterfly", 0);
    s.advance(2.s());
    s.observe(fv).armor.assert_eq(fixed!(4));
    s.advance(4.3.s());
    s.observe(fv).armor.assert_eq(fixed!(9));
    s.observe(fv).attack_damage.assert_eq(121);

    s.hero(fv).drop_item("item_butterfly", ARENA_WEST);
    s.advance(200.ms());
    s.observe(fv).item("item_butterfly").has.assert_false();
    s.observe(fv).armor.assert_eq(fixed!(4));
    s.observe(fv).attack_damage.assert_eq(61);
}

/// Butterfly evasion: `30%` single, `51%` multiplicative with 2 Butterflies (`1 - 0.7^2`),
/// bypassed completely by Bloodthorn True Strike (`100%` hit rate).
#[test]
fn butterfly_evasion_30_pct_stacks_multiplicatively_and_bypassed_by_true_strike() {
    // Attacker: L1 Mars (BAT 1.8, AS 118 + 280 Moon Shards + 100 Bloodthorn = 498 AS -> 1.8/4.98 = 0.361s/hit;
    // dmg = 53 + 10 (Bloodthorn) = 63 avg -> low per-hit dmg so ranged defender Lina easily survives!).
    // Defender: L1 Lina (ranged -> zero melee damage block; base armor 3.5 + 5 Butterfly = 8.5 -> /1.51 -> 41.7/hit)
    // with 3x Heart (~3400+ HP, zero risk of dying).
    let (mut s, [atk, def]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_bloodthorn"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_butterfly"),
    ])
    .passive()
    .build();

    // 1. Control: Bloodthorn True Strike for 3.6s (~10-11 hits, 0% miss -> 11 * 41.7 = ~459).
    s.hero(atk).use_item_on("item_bloodthorn", def).until_cast();
    s.advance(100.ms());
    let m_ts = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(3.6.s());
    s.hero(atk).stop();
    s.observe_damage_since(m_ts, def)
        .by_attack()
        .assert_in(Interval::data(
            "Bloodthorn True Strike bypasses Butterfly over 3.6s (10..=11 hits * 41.7 on 8.5 armor)",
            380..=500,
        ));

    // 2. 1 Butterfly (30% evasion) over 14.4s (~40 swings, 1st hit landed + ~39 swings * 0.70 = 28.3 hits):
    // Binomial 3.5σ on n=39, p=0.70: σ=2.86 -> [18..=38] + 1 = [19..=39] hits * 41.7 = [750..=1680].
    s.advance(2.5.s());
    s.hero(def).refresh_hero(true, true);
    s.advance(100.ms());
    let m_ev1 = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(14.4.s());
    s.hero(atk).stop();
    s.observe_damage_since(m_ev1, def)
        .by_attack()
        .assert_in(Interval::data(
            "1 Butterfly (30% evasion) over 14.4s (~40 swings, 3.5sigma = 19..=39 hits * 41.7)",
            750..=1680,
        ));

    // 3. 2 Butterflies (51% multiplicative evasion; armor 13.5 -> /1.81 -> 34.8/hit) over 14.4s:
    // Binomial 3.5σ on n=39, p=0.49: σ=3.12 -> [8..=30] + 1 = [9..=31] hits * 34.8 = [290..=1130].
    s.hero(def).item("item_butterfly").refresh_hero(true, true);
    s.advance(100.ms());
    let m_ev2 = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(14.4.s());
    s.hero(atk).stop();
    s.observe_damage_since(m_ev2, def)
        .by_attack()
        .assert_in(Interval::data(
            "2 Butterflies (51% evasion, 13.5 armor) over 14.4s (3.5sigma = 9..=31 hits * 34.8)",
            290..=1130,
        ));
}

/// Butterfly grants flat `+30` attack speed (NOT `+30%` of base attack speed) in Dota 7.42a:
/// verified on high-AGI L25 Faceless Void + 3x Eaglesong (`208` AGI, `338` total AS -> 19 hits
/// in 10s; `+30%` base AS would give `400` AS -> 24 hits).
#[test]
fn butterfly_attack_speed_bonus_on_high_agi_hero() {
    // Ranged defender Lina (armor 3.5 -> /1.21, zero melee damage block) with 4x Heart (~4500+ HP).
    // L25 FV: AGI = 24 + 24*3.3 = 103.2 (floor 103) + 75 (3x Eagle) + 30 (Butterfly) = 208 AGI.
    // Avg dmg = 37 + 208 + 30 = 275 (272..278) -> on 3.5 armor (/1.21) = 227.3/hit.
    // Flat +30 AS -> 338 AS -> 1.7 / 3.38 = 0.503s (ceil to 16 ticks = 0.533s) -> 19 hits in 10s = 4318 dmg.
    // (+30% base AS would give 400 AS -> 24 hits = ~5455 dmg.)
    let (mut s, [fv, target]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .item("item_eagle")
            .item("item_eagle")
            .item("item_eagle")
            .item("item_butterfly"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(fv).attack(target).until_hit_on(target);
    s.advance(10.s());
    s.hero(fv).stop();
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "L25 FV + 3x Eagle + Butterfly flat +30 AS (338 AS): 19..=20 hits * 227.3 on Lina",
            4150..=4650,
        ));
}

/// Manta illusions inherit Butterfly's `+30` AGI (`+5` armor, `+30` base damage on AGI hero),
/// do NOT deal its `+30` green bonus damage on attacks.
#[test]
fn butterfly_agi_inherited_by_manta_illusions_not_bonus_damage() {
    // L1 Faceless Void (AGI 24, base dmg 34..40+24=58..64) + Manta (+26 AGI) + Butterfly (+30 AGI, +30 bonus):
    // Total AGI = 80 -> armor = 80/6, base dmg = 114..120 (avg 117).
    // Manta melee illusion deals 33% of BASE dmg (114..120 * 0.33 = 37.6..39.6) against Lina armor 3.5 (/1.21)
    // = 31..=33 per hit! (If +30 green bonus were dealt, 147 * 0.33 / 1.21 = 40.1/hit!)
    let (mut s, [fv, target]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .item(ItemId::MANTA)
            .item("item_butterfly"),
        Seat::dire(HeroId::LINA).east(1000).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(fv).armor.assert_eq(Fixed::from_ratio(80, 6));
    s.observe(fv).attack_damage.assert_eq(147);

    s.hero(fv).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(fv, 0);
    let ill1 = s.illusion(fv, 1);
    s.hero(fv).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.hero(target).at(arena_east(220)).hold();
    s.advance(100.ms());

    s.observe(ill0).armor.assert_eq(Fixed::from_ratio(80, 6));
    let m = s.checkpoint();
    s.unit(ill0).attack(target).until_hit_on(target);
    s.unit(ill0).stop();
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "Manta melee illusion deals 33% of 114..120 base dmg on 3.5 armor (no +30 bonus): 31..=33",
            31..=33,
        ));
}
