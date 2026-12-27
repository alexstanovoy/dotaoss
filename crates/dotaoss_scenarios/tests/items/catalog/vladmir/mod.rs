//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Vladmir's Offering (`item_vladmir`).
//!
//! Covers: self stats (+2 armor, +0.75 mana regen/s) + 1200-radius Vladmir's Aura (+1 armor,
//! +1.0 mana regen/s, +18% base attack damage ONLY — never green bonus damage, +20% hero lifesteal
//! / +12% creep lifesteal for BOTH melee and ranged allies), non-stacking across two holders,
//! 0.5 s linger, auto-combine from Buckler + Basilius + Morbid Mask + Blades of Attack, Break
//! invariance, the exact +18% of base damage, an aura that Chasm Stone does NOT widen, and
//! non-VScript `DisassembleRule::Always` checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{EffectId as Ef, HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn vladmir_self_and_aura_armor_mana_regen_linger_and_no_double_stack() {
    // Carrier L1 Earthshaker (armor 4.0, base mana_regen 1.15/s):
    //   + Vladmir (+2 self +1 aura = +3 armor -> 7.0; +0.75 self +1.0 aura = +1.75 mana_regen -> 2.90/s).
    // Ally_in L1 Lina at +1100 (base armor 3.5): gets +1 armor -> 4.5.
    // Ally_out L1 Sniper at +1250: outside 1200 -> unaffected.
    let (mut s, [carrier, ally_in, ally_out, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_vladmir"),
        Seat::rad(HeroId::LINA).east(1100),
        Seat::rad(HeroId::SNIPER).east(1250),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    s.observe(carrier).armor.assert_eq(fx(7));
    s.observe(ally_in)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_true();
    s.observe(ally_in)
        .armor
        .assert_ratio(9, 2, "L1 Lina 3.5 + 1.0 Vladmir aura = 4.5");

    s.observe(ally_out)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_false();
    s.observe(ally_out)
        .armor
        .assert_ratio(9, 2, "L1 Sniper outside aura = 4.5");

    // Measure carrier mana regen over 10s from 50 mana: 2.90/s * 10 = +29 mana!
    s.hero(carrier).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(carrier)
        .mana
        .assert_in(Interval::data("50 + 10s * 2.90/s = 79", 78..=80));

    // Break does not disable Vladmir's aura; backpacking removes aura after 0.5s linger!
    s.hero(carrier).break_passives(2.s());
    s.advance(200.ms());
    s.observe(ally_in)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_true();

    s.hero(carrier)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(1.0.s());
    s.observe(ally_in)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_false();
    s.observe(ally_in).armor.assert_ratio(
        7,
        2,
        "Lina back to 3.5 armor after Vladmir backpack linger",
    );

    // Restore Vladmir and give ally_in a 2nd Vladmir: does NOT double-stack +1 aura armor!
    s.advance(5.0.s());
    s.hero(carrier)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(ally_in).item("item_vladmir");
    s.advance(200.ms());
    // Lina: 3.5 base + 2 self + 1 single aura = 6.5 (NOT 7.5!).
    s.observe(ally_in)
        .armor
        .assert_ratio(13, 2, "Lina 3.5 + 2 self + 1 single aura = 6.5");
}

#[test]
fn vladmir_aura_18pct_base_damage_only_exact_bonus() {
    // Controls: Vladmir armor (+3 on carrier -> 7.0, +1 on ally -> 4.5) matches in both engines.
    // Property: +18% applies ONLY to base damage (ES 56*1.18 = 66.08 -> 66; Lina 53*1.18 + 30 green = 92.54 -> 92).
    let (s, [carrier, ally_in, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_vladmir"),
        Seat::rad(HeroId::LINA)
            .east(400)
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .item("item_quarterstaff"),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    s.observe(carrier).armor.assert_eq(fx(7));
    s.observe(ally_in)
        .armor
        .assert_ratio(9, 2, "control: Vladmir aura active on ally");
    s.observe(carrier).attack_damage.assert_in(Interval::data(
        "ES 56 * 1.18 = 66.08 (live 61..71 -> 66)",
        66..=66,
    ));
    s.observe(ally_in).attack_damage.assert_in(Interval::data(
        "Lina 53*1.18 + 30 green = 92.54 (live 88..96 -> 92)",
        92..=92,
    ));
}

#[test]
fn vladmir_aura_lifesteals_20pct_on_heroes_and_12pct_on_creeps_for_ranged_ally() {
    // Ranged ally Sniper boosted by Vladmir's Aura attacks enemy hero Lina AND enemy lane creep!
    let (mut s, [carrier, sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_vladmir")
            .passive(),
        Seat::rad(HeroId::SNIPER)
            .offset(0, 150)
            .item("item_demon_edge")
            .item("item_demon_edge")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(carrier, Team::Dire, arena_east(250));
    s.advance(200.ms());

    // 1. Hit enemy hero Lina (3.5 armor -> 0.82645 mult): Sniper + 2x Demon Edge (+80) + Vladmir (+18% base)
    //    deals 111..118 post-armor -> 20% lifesteal = ~22..24 HP healed!
    s.hero(sniper).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_h0 = s.observe(sniper).hp;
    let mh = s.checkpoint();
    s.hero(sniper).attack(foe).until_hit_on(foe);
    s.hero(sniper).stop();
    s.advance(100.ms());
    s.observe_damage_since(mh, foe)
        .by_attack()
        .assert_in(Interval::data(
            "(40..=46 * 1.18 + 80) * 1.059 of Keen Scope at 381 units, by 3.5 armor",
            111..=118,
        ));
    (s.observe(sniper).hp - hp_h0)
        .assert_in(Interval::data("20% hero lifesteal + ~0.7s regen", 20..=26));

    // 2. Hit enemy lane creep (2 armor -> 0.89286 mult): ~120..126 dmg -> 12% creep lifesteal (~15) + ~1.2s regen (~2.6) = 15..19 HP!
    s.hero(sniper).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp_c0 = s.observe(sniper).hp;
    s.hero(sniper).attack(creep).until_hit_on(creep);
    s.hero(sniper).stop();
    s.advance(100.ms());
    (s.observe(sniper).hp - hp_c0)
        .assert_in(Interval::data("12% creep lifesteal + ~1.2s regen", 14..=19));
}

#[test]
fn vladmir_auto_combines_from_four_components() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_buckler")
            .item("item_ring_of_basilius")
            .item("item_lifesteal"),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();

    s.observe(hero).item("item_vladmir").has.assert_false();
    s.hero(hero).item("item_blades_of_attack");
    // Wait 0.7s so Buckler's 0.5s aura linger expires and pure Vladmir armor (+2 self +1 aura = 7.0) settles.
    s.advance(700.ms());
    s.observe(hero).item("item_vladmir").has.assert_true();
    s.observe(hero).armor.assert_eq(fx(7));
}

#[test]
fn vladmir_aura_is_not_widened_by_chasm_stone() {
    // 1230 u is outside 1200 under both centre and hull-edge distance (1230 - 24 > 1200) and
    // inside the 1240 u a widened aura would reach. Control: an ally at 1100 u keeps the aura.
    let (mut s, [carrier, ally_in, ally_edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_vladmir")
            .item("item_chasm_stone"),
        Seat::rad(HeroId::LINA).east(1100),
        Seat::rad(HeroId::SNIPER).east(1230),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    s.advance(200.ms());
    s.observe(carrier).armor.assert_eq(fx(7));
    s.observe(ally_in)
        .armor
        .assert_ratio(9, 2, "control: L1 Lina 3.5 + 1.0 aura at 1100 u");
    s.observe(ally_edge)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_false();
    s.observe(ally_edge).armor.assert_ratio(
        9,
        2,
        "L1 Sniper 27/6 = 4.5 without the aura at 1230 u",
    );
}

/// Intentional DotaOSS clean rule (live Dota 7029 caches Vladmir's aura radius on attach):
/// Vladmir's Offering aura radius should follow live AoE bonuses rather than caching
/// `AoeRead::OnAttach` forever after Gleipnir / Chasm Stone is dropped (`core/src/aoe.rs:14`).
#[test]
#[ignore = "pv3 RED: R4-042 Vladmir aura caches AoeRead::OnAttach radius forever after dropping AoE bonus (core/src/aoe.rs:14)"]
fn vladmir_aura_updates_radius_live_when_aoe_bonus_dropped() {
    let (mut s, [carrier, ally_edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .item("item_gungir")
            .item("item_vladmir"),
        Seat::rad(HeroId::SNIPER).level(1).east(1240),
        Seat::dire(HeroId::AXE).level(1).east(1100),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    // Control: with Gleipnir (+75 AoE -> 1275u), ally at 1240u receives Vladmir aura.
    s.observe(ally_edge)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_true();

    // Drop Gleipnir: aura radius must shrink back to 1200u so ally at 1240u loses Vladmir aura
    // after the 0.5s aura linger (dotaoss keeps permanent ghost +75u via AoeRead::OnAttach).
    s.hero(carrier).drop_item("item_gungir", arena_east(-60));
    s.advance(1.0.s());
    s.observe(ally_edge)
        .has_effect(Ef::VLADMIR_AURA)
        .assert_false();
}
