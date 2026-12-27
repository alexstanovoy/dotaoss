//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Forager's Kit (`item_foragers_kit`,
//! Tier 1 neutral artifact) and its three sub-consumables (`item_foragers_health`,
//! `item_foragers_stats`, `item_foragers_mana`).
//!
//! Covers: carried passive bonuses (`item_foragers_health` +2 damage, `item_foragers_stats` +3 MS,
//! `item_foragers_mana` +2 INT) AND consume effects (`item_foragers_health` 10 s 1% max HP/s regen
//! buff broken by enemy hero damage, `item_foragers_stats` permanent +1 primary attribute,
//! `item_foragers_mana` instant `50 + 5%` mana replenish), Forager's Kit does not trigger without
//! a nearby tree, and non-VScript Tier 1 Madstone + planted-tree foraging reward checks.

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn foragers_kit_sub_consumables_carried_passives_and_consume_effects() {
    // Carried passives BEFORE consumption:
    // - item_foragers_health: +2 bonus damage (L1 ES 56 -> 58).
    // - item_foragers_stats: +3 bonus MS (L1 ES 315 -> 318).
    // - item_foragers_mana: +2 INT (L1 Lina max_mana 411 -> 435, dmg 53 -> 55).
    // On consumption:
    // - item_foragers_health: loses carried +2 dmg (58 -> 56), grants 10 s +1% max_hp/s regen buff
    //   (+6.4/s -> 9.6/s total = ~38.4 HP over 4 s), broken by enemy hero damage!
    // - item_foragers_stats: loses carried +3 MS (318 -> 315), permanently grants +1 primary stat
    //   (+1 STR on ES -> +20 max_hp = 660, +1 dmg = 57)!
    // - item_foragers_mana: loses carried +2 INT (435 -> 411 max_mana, 55 -> 53 dmg), immediately
    //   replenishes ~62..64 mana from 100!
    let (mut s, [es, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_foragers_health")
            .item("item_foragers_stats"),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .item("item_foragers_mana"),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .build();

    // Verify carried passive bonuses BEFORE eating!
    s.observe(es).attack_damage.assert_eq(58);
    s.observe(es).move_speed.assert_eq(fx(318));
    s.observe(lina).max_mana.assert_eq(435);
    s.observe(lina).attack_damage.assert_eq(55);

    // 1. Eat item_foragers_health: loses +2 carried dmg (58 -> 56), heals +1% max_hp/s over 4 s (~39 HP)!
    s.hero(es).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    s.hero(es)
        .use_item_on("item_foragers_health", es)
        .until_cast();
    s.advance(100.ms());
    s.observe(es).attack_damage.assert_eq(56);
    s.advance(4.0.s());
    (s.observe(es).hp - hp0).assert_in(Interval::data(
        "4.1s regen at 3.2 + 6.4 = 9.6/s -> ~39.4",
        37..=42,
    ));

    // Enemy hero damage breaks item_foragers_health buff (next 3.0 s regens at base 3.2/s = ~9.6 HP, not 28.8!).
    s.hero(foe).hit(es, 30, DamageKind::Magical);
    s.advance(100.ms());
    let hp_after_break = s.observe(es).hp;
    s.advance(3.0.s());
    (s.observe(es).hp - hp_after_break).assert_in(Interval::data(
        "buff broken: base 3.2/s * 3 = 9.6 (not 28.8)",
        8..=12,
    ));

    // 2. Eat item_foragers_stats: loses carried +3 MS (318 -> 315), permanently gains +1 STR (+20 HP, +1 dmg)!
    s.hero(es).use_item("item_foragers_stats").until_cast();
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(660);
    s.observe(es).attack_damage.assert_eq(57);
    s.observe(es).move_speed.assert_eq(fx(315));

    // 3. Eat item_foragers_mana: loses carried +2 INT (435 -> 411, dmg 55 -> 53) & replenishes mana (~162..164)!
    s.hero(lina).set_vitals(None, Some(100));
    s.advance(100.ms());
    s.hero(lina).use_item("item_foragers_mana").until_cast();
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(lina).mana.assert_in(Interval::data(
        "scaled mana + 50 + 5% replenish -> ~162..164",
        160..=166,
    ));
}

#[test]
fn foragers_kit_no_trigger_without_nearby_tree() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(
            1,
            "item_foragers_kit",
            Some(item("item_enhancement_alert")),
        ),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    // Open ARENA_WEST has no tree within 250 u: Forager's Kit does not forage or go on cooldown.
    s.advance(2.5.s());
    s.observe(lina)
        .item("item_foragers_kit")
        .cooldown
        .assert_eq(0.s());
    s.observe(lina)
        .item("item_foragers_health")
        .has
        .assert_false();
    s.observe(lina)
        .item("item_foragers_stats")
        .has
        .assert_false();
    s.observe(lina)
        .item("item_foragers_mana")
        .has
        .assert_false();
}
