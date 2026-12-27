//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Daedalus (`item_greater_crit`) and Recipe: Daedalus (`item_recipe_greater_crit`).
//!
//! Build 7029 KV:
//! - `item_greater_crit`: cost `5200`, passive `bonus_damage = 88`, `crit_chance = 30`,
//!   `crit_multiplier = 225` (2.25x).
//! - `item_recipe_greater_crit`: cost `1000`, requires `item_lesser_crit` (2000) +
//!   `item_demon_edge` (2200); total `5200`.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Recipe + components auto-combine into Daedalus; standalone recipe is inert; Daedalus grants
/// `+88` bonus damage (stacking across copies), ignores Mute and Break, drops on backpack/ground.
#[test]
fn greater_crit_recipe_combine_88_damage_mute_break_backpack_and_drop() {
    // L1 Mars: base dmg 53 (49..57).
    let (mut s, [mars, _foe]) =
        TestServer::arena([Seat::rad(HeroId::MARS), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();

    s.observe(mars).attack_damage.assert_eq(53);

    // Standalone recipe gives 0 bonus damage.
    s.hero(mars).item("item_recipe_greater_crit");
    s.advance(100.ms());
    s.observe(mars)
        .item("item_recipe_greater_crit")
        .has
        .assert_true();
    s.observe(mars).attack_damage.assert_eq(53);

    // Adding Crystalys + Demon Edge auto-combines into Daedalus (+88 dmg -> 141).
    s.hero(mars)
        .item("item_lesser_crit")
        .item("item_demon_edge");
    s.advance(100.ms());
    s.observe(mars).item("item_greater_crit").has.assert_true();
    s.observe(mars)
        .item("item_recipe_greater_crit")
        .has
        .assert_false();
    s.observe(mars).attack_damage.assert_eq(141);

    // Mute and Break do not strip +88 bonus damage.
    s.hero(mars).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(mars).muted.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).attack_damage.assert_eq(141);

    // Backpack (>5s -> 6s mute) and drop at ARENA_WEST strip +88 damage.
    s.advance(2.1.s());
    s.hero(mars).backpack("item_greater_crit", 0);
    s.advance(100.ms());
    s.observe(mars).attack_damage.assert_eq(53);
    s.advance(5.5.s());
    s.hero(mars).unbackpack("item_greater_crit", 0);
    s.advance(2.s());
    s.observe(mars).attack_damage.assert_eq(53);
    s.advance(4.3.s());
    s.observe(mars).attack_damage.assert_eq(141);

    s.hero(mars).drop_item("item_greater_crit", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).item("item_greater_crit").has.assert_false();
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Daedalus `30%` crit at `225%` multiplier (`+37.5%` expected DPS) increases attack damage over
/// a volley, persists through Break, and stacks independently with a second Daedalus
/// (`1 - 0.7^2 = 51%` chance -> `+63.75%` expected DPS, never 2.25*2.25x).
#[test]
fn greater_crit_225_pct_proc_ignores_break_and_stacks_diminishingly() {
    // Attacker: L1 Mars (BAT 1.8, AS 118 + 280 Moon Shards = 398 AS -> 1.8/3.98 = 0.452s -> ~34 hits in 15s).
    // Ranged defender: L1 Lina (armor 3.5 + 2x Platemail +20 = 23.5 -> /2.41) with 4x Heart (~4400+ HP)
    // so target NEVER dies across any 15s volley!
    let (mut s, [atk, def]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_greater_crit"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_platemail"),
    ])
    .passive()
    .build();

    // 1 Daedalus: avg raw hit = 53 + 88 = 141; on 23.5 armor (/2.41) = 58.5 non-crit, 131.6 crit.
    // Over 15s (~33 hits): 0 crits = ~1930; 30% crits expected = 33 * 58.5 * 1.375 = 2655.
    // Binomial 3.5σ on n=33, p=0.30: σ=2.63 -> crits in [1, 19] -> dmg in [2000, 3400].
    let m1 = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(15.s());
    s.hero(atk).stop();
    s.observe_damage_since(m1, def)
        .by_attack()
        .assert_in(Interval::data(
            "1 Daedalus over 15s (~33 hits on 23.5 armor, 30% x 225% crit, 3.5sigma)",
            2000..=3400,
        ));

    // Under Break (16s): Daedalus item passive crit STILL procs at full 30% x 225%.
    s.hero(def).refresh_hero(true, true);
    s.hero(atk).break_passives(16.s());
    s.advance(100.ms());
    s.observe(atk).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(15.s());
    s.hero(atk).stop();
    s.observe_damage_since(m_brk, def)
        .by_attack()
        .assert_in(Interval::data(
            "1 Daedalus under Break still crits (30% x 225%, 3.5sigma)",
            2000..=3400,
        ));

    // 2nd Daedalus: avg raw hit = 53 + 176 = 229; on 23.5 armor (/2.41) = 95.0 non-crit, 213.8 crit.
    // 51% independent crit chance -> expected 33 * 95.0 * 1.6375 = 5134 (Wait: target HP ~4500!
    // Use 9s volley (~20 hits): expected 20 * 95.0 * 1.6375 = 3111 -> target survives with >1300 HP!).
    // Binomial 3.5σ on n=20, p=0.51: σ=2.24 -> crits in [2, 18] -> dmg in [2100, 4150].
    s.advance(1.5.s());
    s.hero(def).refresh_hero(true, true);
    s.hero(atk).item("item_greater_crit");
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(atk).attack(def).until_hit_on(def);
    s.advance(9.s());
    s.hero(atk).stop();
    s.observe_damage_since(m2, def)
        .by_attack()
        .assert_in(Interval::data(
            "2 Daedalus over 9s (~20 hits on 23.5 armor, 51% x 225% independent crits, 3.5sigma)",
            2100..=4150,
        ));
}

/// Manta illusions do NOT deal Daedalus's `+88` green bonus damage, but DO inherit its
/// `30%` / `225%` critical strike passive on their base damage.
#[test]
fn greater_crit_manta_illusions_inherit_crit_not_bonus_damage() {
    // L1 Faceless Void (AGI 24, base dmg 61) + Manta (+26 AGI -> 87 base dmg) + 2x Moon Shard
    // (+280 AS -> 445 AS, 1.7/4.45 = 0.382s -> ~37 hits in 14s) + 2x Daedalus (51% crit!).
    // Ranged defender Lina (armor 3.5 -> /1.21, zero melee block) with 2x Heart:
    // Manta melee illusion deals 33% of BASE dmg only: 87 * 0.33 / 1.21 = 23.7 non-crit, 53.4 crit.
    // Over 14s (~36 hits): 0 crits = ~854; 51% x 225% crit expected = 36 * 23.7 * 1.6375 = 1397.
    // (If +176 green bonus were dealt, 263 * 0.33 / 1.21 = 71.7/hit -> ~4200 dmg!)
    // Binomial 3.5σ on n=36, p=0.51: σ=3.0 -> [8..=29] crits -> [1080..=1780].
    let (mut s, [fv, target]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .item(ItemId::MANTA)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_greater_crit")
            .item("item_greater_crit"),
        Seat::dire(HeroId::LINA)
            .east(1000)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(fv).attack_damage.assert_eq(263);
    s.hero(fv).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(fv, 0);
    let ill1 = s.illusion(fv, 1);
    s.hero(fv).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.hero(target).at(arena_east(220)).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill0).attack(target).until_hit_on(target);
    s.advance(14.s());
    s.unit(ill0).stop();
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "Single Manta illusion with 2x Daedalus crits at 51% x 225% on base dmg only (~36 hits)",
            1080..=1780,
        ));
}
