//! Comprehensive parity scenarios for Ristul's Devotion (`item_ristuls_devotion`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 3800 (`item_vladmir` 2200 + `item_splintmail` 950 + `item_voodoo_mask` 650,
//! 0-cost recipe), `DisassembleRule::Always`, carried `+8` armor & `+1` mana regen,
//! allied aura (`1200` radius, `affected_by_aoe_increase`): `+2` armor, `+1` mana regen,
//! `+20%` attack lifesteal (`12%` vs creeps), `+18%` spell lifesteal, `+18%` base damage.
//! Supersedes Vladmir's Offering and Buckler auras.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn ristuls_devotion_carrier_stats_and_ally_aura_armor_mana_regen_and_base_damage() {
    // Use L1 Lion (carrier, armor 3, mana_regen 0.95/s, dmg 51) and L1 Tidehunter (ally,
    // armor 2.5, mana_regen 1.0/s, base dmg 50..=56 avg 53, no attack-damage innate).
    let (mut s, [carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::TIDEHUNTER).east(200),
        Seat::dire(HeroId::LION).east(400),
    ])
    .passive()
    .build();

    s.observe(carrier).armor.assert_eq(fx(3));
    s.observe(ally)
        .armor
        .assert_ratio(5, 2, "L1 Tidehunter armor 15/6");
    s.observe(ally).attack_damage.assert_eq(53);
    s.observe(foe).armor.assert_eq(fx(3));

    s.hero(carrier).item("item_ristuls_devotion");
    s.advance(100.ms());

    // Carrier: +8 carried + +2 aura = 13 armor; ally Tidehunter: 2.5 + 2 = 4.5 armor; foe unchanged.
    s.observe(carrier)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();
    s.observe(carrier).armor.assert_eq(fx(13));
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 Ristul aura = 4.5");
    s.observe(foe).armor.assert_eq(fx(3));

    // +18% base damage aura on Tidehunter: 53 + floor(53 * 0.18 = 9.54) -> 62.
    s.observe(ally).attack_damage.assert_eq(62);
    s.observe(foe).attack_damage.assert_eq(51);

    // Mana regen (direct mana reads from 50 baseline after 10 s):
    // Carrier Lion: 0.95 + 1.0 carried + 1.0 aura = 2.95/s -> 50 + 29.5 = 79..=81.
    // Ally Tidehunter: 1.0 + 1.0 aura = 2.0/s -> 50 + 20 = 69..=71.
    s.hero(carrier).set_vitals(None, Some(50));
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(10.s());
    s.observe(carrier).mana.assert_in(Interval::data(
        "carrier Lion 50 + 2.95 mana/s * 10 s = 79.5 mana",
        78..=81,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "ally Tidehunter 50 + 2.0 mana/s * 10 s = 70.0 mana",
        69..=71,
    ));
}

#[test]
#[ignore = "pv3 RED: Ristul's Devotion +18% base damage aura on L1 Sven yields attack_damage=76 on live Dota 7029 (Sven Wrath of God included in base damage), while dotaoss computes 75"]
fn ristuls_devotion_base_damage_aura_includes_sven_wrath_of_god_innate() {
    let (mut s, [carrier, sven]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::rad(HeroId::SVEN).east(200)])
            .passive()
            .build();

    // Control: baseline L1 Sven attack_damage is 65 in both engines.
    s.observe(sven).attack_damage.assert_eq(65);
    s.hero(carrier).item("item_ristuls_devotion");
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    // Exact 1-point interval (Lua assert_eq has ±1 whole-stat slack).
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L1 Sven (65 avg) + 18% Ristul's base damage aura = 76 on live 7029",
        76..=76,
    ));
}

#[test]
fn ristuls_devotion_auto_combines_from_vladmir_splintmail_and_voodoo_mask() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).item("item_vladmir").item("item_splintmail");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ristuls_devotion")
        .has
        .assert_false();

    // Adding Voodoo Mask completes the 0-cost recipe; wait past 0.5 s Vladmir aura linger.
    s.hero(lion).item("item_voodoo_mask");
    s.advance(0.7.s());
    s.observe(lion)
        .item("item_ristuls_devotion")
        .has
        .assert_true();
    s.observe(lion).item("item_vladmir").has.assert_false();
    s.observe(lion).item("item_splintmail").has.assert_false();
    s.observe(lion).item("item_voodoo_mask").has.assert_false();
    s.observe(lion).armor.assert_eq(fx(13));
}

#[test]
#[ignore = "pv3 RED: after combining Vladmir's + Splintmail + Voodoo Mask into Ristul's Devotion, live Dota 7029 lets Vladmir's +1 armor aura linger 0.5 s alongside Ristul's (+14 armor at 0.1 s, dropping to 13 at 0.7 s), while dotaoss immediately strips Vladmir's aura (armor=13 at 0.1 s)"]
fn ristuls_devotion_vladmir_component_aura_lingers_briefly_after_assembly() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).item("item_vladmir").item("item_splintmail");
    s.advance(100.ms());
    // Control: Vladmir (+1 aura + 2 carried = +3) + Splintmail (+7) + Lion base (3) = 13? Wait:
    // Vladmir has +2 carried + +1 aura armor (= +3) -> 3 + 3 + 7 = 13 before combine!
    s.observe(lion).item("item_vladmir").has.assert_true();

    s.hero(lion).item("item_voodoo_mask");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ristuls_devotion")
        .has
        .assert_true();
    // Lion 3 + Ristul's 8 carried + 2 aura + Vladmir's lingering +1 aura.
    s.observe(lion).armor.assert_eq(fx(14));
    s.advance(300.ms());
    s.observe(lion).armor.assert_eq(fx(14));
    // Control: once the 0.5 s linger ends both engines read 3 + 8 + 2 = 13.
    s.advance(300.ms());
    s.observe(lion).armor.assert_eq(fx(13));
}

#[test]
fn ristuls_devotion_aura_attack_lifesteal_20pct_on_heroes() {
    // Ally Tidehunter (base dmg 50..=56 + 18% Ristul's = 59..=66 + 80 Demon Edge = 139..=146)
    // attacks enemy Lion (3 armor, mult 100/118 -> 117..=124 dmg; 20% lifesteal = 23..=25 HP).
    let (mut s, [_carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_ristuls_devotion")
            .east(-200)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_demon_edge")
            .item("item_demon_edge")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(ally).set_vitals(Some(200), None);
    let hp_h0 = s.observe(ally).hp;
    let m_h = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe_damage_since(m_h, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Tidehunter (50..=56 + 18% base + 80 green = 139..=146) vs Lion 3 armor",
            117..=125,
        ));
    // 20% of 117..=125 = 23.4..=25.0 + ~0.6 s of Tidehunter 2.75 HP/s (~1.65 HP) -> 24..=28 HP.
    (s.observe(ally).hp - hp_h0).assert_in(Interval::data(
        "20% hero attack lifesteal (~24 HP) + 0.6 s Tidehunter regen (~1.7 HP)",
        24..=28,
    ));
}

#[test]
fn ristuls_devotion_aura_spell_lifesteal_18pct_heroes_and_reduced_on_creeps() {
    // Ally Lina L6 casts Laguna Blade L1 (360 magic dmg in 7.42a) on enemy Lion (27.375% MR ->
    // 261.45 -> 261..=262 dmg; 18% hero spell lifesteal = 47.0..=47.2 HP) and on enemy melee
    // lane creep (0% MR -> 360 dmg; 3.6% creep spell lifesteal = 12.96 HP).
    let (mut s, [_carrier, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_ristuls_devotion")
            .east(-200),
        Seat::rad(HeroId::LINA)
            .level(6)
            .skills(&[(Ab::LAGUNA_BLADE, 1)]),
        Seat::dire(HeroId::LION).east(350).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lina).set_vitals(Some(200), None);
    let hp_h0 = s.observe(lina).hp;
    let m_h = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_hit_on(foe);
    s.observe_damage_since(m_h, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Laguna Blade L1 (360 magic) vs L1 Lion (27.375% MR)",
            261..=262,
        ));
    // 18% of 261.45 = 47.1 + ~0.7 s L6 Lina regen (~2.5 HP) -> 48..=51 HP.
    (s.observe(lina).hp - hp_h0).assert_in(Interval::data(
        "18% hero spell lifesteal (~47.1 HP) + ~0.7 s L6 Lina regen (~2.5 HP)",
        48..=51,
    ));

    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(150));
    s.hero(lina).refresh();
    s.advance(100.ms());
    s.hero(lina).set_vitals(Some(200), None);
    let hp_c0 = s.observe(lina).hp;
    let m_c = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, creep)
        .until_hit_on(creep);
    s.observe_damage_since(m_c, creep)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(360);
    // 3.6% of 360 = 12.96 + ~0.7 s L6 Lina regen (~2.5 HP) -> 14..=17 HP.
    (s.observe(lina).hp - hp_c0).assert_in(Interval::data(
        "3.6% creep spell lifesteal (~13 HP) + ~0.7 s L6 Lina regen (~2.5 HP)",
        14..=17,
    ));
}

#[test]
fn ristuls_devotion_aura_radius_1200_and_linger() {
    let (mut s, [carrier, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ristuls_devotion"),
        Seat::rad(HeroId::TIDEHUNTER).east(1180),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Inside 1200 radius (1180 u): aura active (2.5 + 2 = 4.5 armor).
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 Ristul aura");

    // Clearly outside 1200 + 24 hull (1240 u): lingers 0.5 s, expires by 0.8 s.
    s.hero(ally).at(arena_east(1240));
    s.advance(0.2.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.advance(0.6.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();
    s.observe(ally)
        .armor
        .assert_ratio(5, 2, "Tidehunter base 2.5 armor");

    // Valve 7.42a bug: live Dota caches item aura radius on attach, so equipping Shiva's Guard
    // (+60 AoE) AFTER Ristul's Devotion fails to expand the aura at 1240 u, contradicting the
    // reverse equip order (`ristuls_devotion_aura_widened_by_shivas_guard_aoe_bonus`).
    // DotaOSS cleanly evaluates AoE bonus dynamically on every tick.
    s.hero(carrier).item("item_shivas_guard");
    s.advance(0.8.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .expect_dota_bug(
            "dota-742a-cached-item-aura-aoe",
            "live Dota 7029 caches Ristul's Devotion aura radius at attach; equipping Shiva's after Ristul's fails to widen aura (whereas Shiva's before Ristul's widens to 1260 u)",
        )
        .assert_true();
    s.observe(ally)
        .armor
        .expect_dota_bug(
            "dota-742a-cached-item-aura-aoe",
            "live Dota 7029 caches Ristul's Devotion aura radius at attach",
        )
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 with Shiva +60 AoE");
}

#[test]
fn ristuls_devotion_aura_widened_by_shivas_guard_aoe_bonus() {
    // Equipping Shiva's Guard (+60 AoE) with Ristul's widens the aura to 1260 u in both engines:
    // 1240 u receives aura, 1320 u does not.
    let (mut s, [_carrier, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_shivas_guard")
            .item("item_ristuls_devotion"),
        Seat::rad(HeroId::TIDEHUNTER).east(1240),
    ])
    .passive()
    .build();
    s.advance(0.8.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 at 1240 u with Shiva's +60 AoE");

    s.hero(ally).at(arena_east(1320));
    s.advance(0.8.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();
    s.observe(ally)
        .armor
        .assert_ratio(5, 2, "Tidehunter base 2.5 outside 1260 + 24");
}

#[test]
#[ignore = "pv3 RED: item aura radius includes target 24 u hull bound on live Dota 7029 (ally at 1220 u keeps Ristul's aura=true and armor=4.5), while dotaoss only adds target hull bound for Tower Protection Aura (aura=false, armor=2.5)"]
fn ristuls_devotion_aura_radius_includes_target_hull_bound_at_1220u() {
    let (mut s, [_carrier, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ristuls_devotion"),
        Seat::rad(HeroId::TIDEHUNTER).east(1180),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: inside 1180 u both engines apply aura; outside 1240 u both drop it.
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.hero(ally).at(arena_east(1240));
    s.advance(0.7.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();

    // Control at the boundary: 1228 u lies past 1200 + 24 hull in both engines.
    s.hero(ally).at(arena_east(1228));
    s.advance(0.7.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();
    // At 1220 u (1220 - 24 hull = 1196 <= 1200), live Dota 7029 grants the aura.
    s.hero(ally).at(arena_east(1220));
    s.advance(0.2.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 inside 1200 + 24 hull");
}

#[test]
fn ristuls_devotion_does_not_stack_and_supersedes_vladmir_and_buckler() {
    let (mut s, [_c1, _c2, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ristuls_devotion"),
        Seat::rad(HeroId::LION)
            .east(-100)
            .item("item_ristuls_devotion")
            .item("item_vladmir")
            .item("item_buckler"),
        Seat::rad(HeroId::TIDEHUNTER).east(150),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Single Ristul's aura (+2 armor -> 4.5, +18% base dmg -> 62), NOT doubled by 2nd Ristul's,
    // Vladmir's (+1), or Buckler (+1).
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "single Ristul's +2 armor on Tidehunter");
    s.observe(ally).attack_damage.assert_eq(62);
}

#[test]
fn ristuls_devotion_backpack_drop_break_mute_and_manta_illusions() {
    let (mut s, [carrier, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_ristuls_devotion")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::TIDEHUNTER).east(200),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 Ristul aura");

    // Move carrier and illu1 away FIRST so ARENA_WEST is guaranteed vacant regardless of Manta shuffle!
    s.hero(carrier).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu0 = s.illusion(carrier, 0);
    let illu1 = s.illusion(carrier, 1);
    s.hero(carrier).at(arena_east(1500));
    s.unit(illu1).at(arena_east(1600));
    s.unit(illu0).at(ARENA_WEST);
    s.advance(0.8.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Manta illusion sustains Ristul's aura");

    // Destroy illusions before returning carrier to ARENA_WEST so only carrier's own Ristul's aura runs.
    s.hero(carrier).destroy(illu0).destroy(illu1);
    s.hero(carrier).at(ARENA_WEST);
    s.advance(0.2.s());
    s.hero(carrier).break_passives(2.s()).mute(2.s());
    s.advance(0.7.s());
    s.observe(carrier).broken.assert_true();
    s.observe(carrier).muted.assert_true();
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Break + Mute do not disable Ristul's aura");
    s.advance(1.5.s());

    // Backpack -> aura expires after 0.5 s linger (stay 6 s in backpack past grace).
    s.hero(carrier).backpack("item_ristuls_devotion", 0);
    s.advance(6.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();
    s.observe(ally)
        .armor
        .assert_ratio(5, 2, "Tidehunter base 2.5 while Ristul's in backpack");

    // Unbackpack (6 s mute -> wait 6.5 s), then drop -> aura expires.
    s.hero(carrier).unbackpack("item_ristuls_devotion", 0);
    s.advance(6.5.s());
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Ristul's aura returns after 6 s backpack mute");
    s.hero(carrier)
        .drop_item("item_ristuls_devotion", arena_east(30));
    s.advance(0.8.s());
    s.observe(carrier)
        .item("item_ristuls_devotion")
        .has
        .assert_false();
    s.observe(ally)
        .armor
        .assert_ratio(5, 2, "Tidehunter base 2.5 after Ristul's dropped");
}

#[test]
fn ristuls_devotion_supersedes_vladmir_from_a_separate_carrier() {
    let (mut s, [_ristul, _vlad, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ristuls_devotion"),
        Seat::rad(HeroId::LION).east(-100).item("item_vladmir"),
        Seat::rad(HeroId::TIDEHUNTER).east(150),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Tidehunter 2.5 base + 2 Ristul's aura: a second carrier's Vladmir's (+1) does not stack.
    s.observe(ally)
        .armor
        .assert_ratio(9, 2, "Tidehunter 2.5 + 2 Ristul's aura");
    // 53 base + floor(53 * 0.18) Ristul's; Vladmir's damage aura does not add on top.
    s.observe(ally).attack_damage.assert_eq(62);
}

#[test]
fn ristuls_devotion_aura_attack_lifesteal_12pct_on_creeps() {
    // The same Tidehunter swing on a lane creep without, then with the aura.
    let (mut s, [carrier, tide]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_ristuls_devotion")
            .east(-1500)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_demon_edge", "item_demon_edge"])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(tide, Team::Dire, arena_east(100));
    s.advance(500.ms());

    // Control: carrier 1500 u away, no aura.
    s.hero(tide).set_vitals(Some(200), None);
    let hp0 = s.observe(tide).hp;
    let m0 = s.checkpoint();
    s.hero(tide).attack(creep).until_hit_on(creep);
    s.hero(tide).stop();
    s.observe_damage_since(m0, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Tidehunter 50..=56 + 80 green vs creep 2 armor (x100/112) = 116.1..=121.4",
            116..=122,
        ));
    (s.observe(tide).hp - hp0).assert_in(Interval::data(
        "regen only: ~0.6 s of Tidehunter ~2.75 HP/s",
        1..=3,
    ));

    s.hero(carrier).at(arena_east(-200));
    s.advance(500.ms());
    s.hero(tide).set_vitals(Some(200), None);
    let hp1 = s.observe(tide).hp;
    let m1 = s.checkpoint();
    s.hero(tide).attack(creep).until_hit_on(creep);
    s.hero(tide).stop();
    s.observe_damage_since(m1, creep)
        .by_attack()
        .assert_in(Interval::data(
            "(50..=56 * 1.18 + 80) vs creep 2 armor (x100/112) = 124.1..=130.4",
            124..=131,
        ));
    (s.observe(tide).hp - hp1).assert_in(Interval::data(
        "12% creep lifesteal of 124..=131 (14.9..=15.7) + regen 1..=3",
        16..=19,
    ));
}

#[test]
fn ristuls_devotion_cached_aura_radius_refreshes_when_reattached() {
    let (mut s, [carrier, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ristuls_devotion"),
        Seat::rad(HeroId::TIDEHUNTER).east(1240),
    ])
    .passive()
    .build();
    s.advance(0.8.s());
    // Control: 1240 u is outside 1200 + 24 without any AoE bonus in both engines.
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_false();

    // Shiva's (+60 AoE) equipped after Ristul's: live still uses the cached 1200 u radius 6.5 s on.
    s.hero(carrier).item("item_shivas_guard");
    s.advance(6.5.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .expect_dota_bug(
            "dota-742a-cached-item-aura-aoe",
            "live Dota 7029 keeps Ristul's Devotion's attach-time radius 6.5 s after Shiva's Guard is equipped",
        )
        .assert_true();

    // Re-attaching Ristul's (backpack, back to slot 0 past the 6 s mute) picks the bonus up in both.
    s.hero(carrier).backpack("item_ristuls_devotion", 0);
    s.advance(200.ms());
    s.hero(carrier).unbackpack("item_ristuls_devotion", 0);
    s.advance(6.8.s());
    s.observe(ally)
        .has_effect(Ef::RISTULS_DEVOTION_AURA)
        .assert_true();
}
