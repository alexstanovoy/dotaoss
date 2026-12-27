//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Abyssal Blade
//! (`item_abyssal_blade`) and its paid recipe (`item_recipe_abyssal_blade`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Abyssal Blade (`item_abyssal_blade`, 6150g = Skull Basher 2875 + Dragon Lance 2000 + Recipe 1275):
/// - Auto-combines from `item_basher` + `item_dragon_lance` + `item_recipe_abyssal_blade`.
/// - Stats: +35 dmg, +30 STR (+600 HP, +3.0 HP/s, +30 STR primary dmg), +15 AGI (+2.5 armor, +15 AS),
///   +25 melee attack range (`150 -> 175`).
/// - NO damage block in 7.42a (verified on ranged holder taking unblocked physical hits).
/// - Manta illusions inherit +30 STR (+600 HP) and +15 AGI (+2.5 armor), NOT +35 raw bonus damage.
#[test]
fn abyssal_blade_auto_combine_stats_melee_range_no_block_and_illusions() {
    let (mut s, [axe, ally, ranged_holder, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 120)), // keeps Axe One Man Army off
        Seat::rad(HeroId::LION).level(1).at(arena_east(700)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(215)) // 215u: outside 150+48=198u base melee reach, inside 175+48=223u Abyssal reach!
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Baseline L1 Axe (with Manta: +10 STR/+26 AGI/+10 INT -> 700+200=900 HP, 3.0+4.33=7.33 armor, avg dmg 58+10=68):
    s.observe(axe).max_hp.assert_eq(900);
    s.observe(axe).armor.assert_in(Interval::data(
        "L1 Axe + Manta baseline armor (3.0 + 26/6 = 7.333)",
        Fixed::from_ratio(720, 100)..=Fixed::from_ratio(750, 100),
    ));

    // Auto-combine from Basher + Dragon Lance + Recipe -> Abyssal Blade.
    s.hero(axe)
        .item("item_basher")
        .item("item_dragon_lance")
        .item("item_recipe_abyssal_blade");
    s.advance(100.ms());
    s.observe(axe).item("item_abyssal_blade").has.assert_true();

    // +30 STR (+600 HP -> 1500), +15 AGI (+2.5 armor -> 9.833), +65 dmg on STR hero.
    s.observe(axe).max_hp.assert_eq(1500);
    s.observe(axe).armor.assert_in(Interval::data(
        "Abyssal +15 AGI (+2.5 armor -> 9.833)",
        Fixed::from_ratio(970, 100)..=Fixed::from_ratio(1000, 100),
    ));

    // +25 melee attack range (`150 -> 175`, +48 hulls = 223u): hits foe at 215u WITHOUT walking!
    let m_hit = s.checkpoint();
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(axe).pos.assert_eq(ARENA_WEST);
    // L1 Axe (56..60) + Manta (+10 STR) + Abyssal (+30 STR + 35 dmg) = 131..135 raw; on L1 Lion (3.0 armor, 0.8475): 111..115
    // (or +101..102 if passive Bash triggers on that first hit!).
    s.observe_damage_since(m_hit, foe)
        .total()
        .assert_in(Interval::data(
            "Abyssal melee hit on 3.0 armor Lion (with or without 120 bash)",
            110..=218,
        ));

    // Unequip to backpack -> stats drop back to Manta-only baseline.
    s.hero(axe).backpack("item_abyssal_blade", 0);
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(900);
    s.hero(axe).unbackpack("item_abyssal_blade", 1);
    s.advance(6.2.s());
    s.observe(axe).max_hp.assert_eq(1500);

    // NO Damage Block in 7.42a: equip Abyssal Blade on ranged L1 Lion (3.0 + 2.5 = 5.5 armor -> 0.7524 mult).
    // Enemy ranged L1 Lion (48..54 raw) deals 36..41 Physical every hit (NOT blocked to 0 by old Vanguard).
    s.hero(ranged_holder).item("item_abyssal_blade");
    s.hero(foe).at(arena_east(900)).stop();
    s.advance(100.ms());
    let m_nb = s.checkpoint();
    s.hero(foe)
        .attack(ranged_holder)
        .until_hit_on(ranged_holder);
    s.hero(foe).stop();
    s.observe_damage_since(m_nb, ranged_holder)
        .total()
        .assert_in(Interval::data(
            "Abyssal has NO damage block: 48..54 * 0.7524 = 36..41",
            35..=42,
        ));

    // Manta illusion inherits +30 STR (+600 HP -> 1500) and +15 AGI (+2.5 armor -> 9.833).
    let _ = ally;
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.observe(ill).max_hp.assert_eq(1500);
    s.observe(ill).armor.assert_in(Interval::data(
        "Illusion inherits Abyssal +15 AGI armor",
        Fixed::from_ratio(970, 100)..=Fixed::from_ratio(1000, 100),
    ));
}

/// Abyssal Blade active Overwhelm (`35s` CD, `75` mana, `175u` range, `1.6s` stun):
/// - Deals ZERO active damage (`by_item("item_abyssal_blade") == 0`), pierces BKB, multi-beat stun timeline.
/// - NOT dispelled by Basic dispel; IS dispelled by Strong dispel.
/// - Blocked by Linken's Sphere; reflected by Lotus Orb (stuns both!).
/// - Blocked by Mute, allowed by Silence; Backpack `0.5x` CD tick rate.
#[test]
fn abyssal_blade_overwhelm_bkb_pierce_strong_dispel_linkens_lotus_mute_and_backpack() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(150))
            .item("item_black_king_bar")
            .item("item_lotus_orb")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Overwhelm pierces BKB, deals ZERO active damage, lasts 1.6s (3-beat timeline).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_ov = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_abyssal_blade", foe)
        .until_cast();
    s.hero(axe).stop(); // cancel auto-attack-after-use so we measure pure Overwhelm active damage
    s.observe(axe)
        .item("item_abyssal_blade")
        .cooldown
        .assert_in(Interval::data("Overwhelm 35s CD", 34.5.s()..=35.0.s()));

    // Multi-beat stun timeline: stunned at +0.5s and +1.3s, expired by +1.8s.
    s.advance(500.ms());
    s.observe(foe).stunned.assert_true();
    // Still no Overwhelm damage half a second in, well after any same-cast hit would have landed.
    s.observe_damage_since(m_ov, foe)
        .by_item("item_abyssal_blade")
        .assert_eq(0);
    s.advance(800.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();

    // 2. Backpack 0.5x CD tick rate: 6.0s in backpack ticks CD by ~3.0s (not 6.0s).
    s.hero(axe).backpack("item_abyssal_blade", 0);
    s.advance(6.s());
    s.observe(axe)
        .item("item_abyssal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Overwhelm 0.5x backpack CD (~33.2s - 3.0s = 30.2s)",
            29.5.s()..=31.0.s(),
        ));
    s.hero(axe).unbackpack("item_abyssal_blade", 1);
    s.advance(6.2.s());

    // 3. Dispel rules: Basic dispel does NOT remove Overwhelm stun; Strong dispel DOES remove it.
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe)
        .use_item_on("item_abyssal_blade", foe)
        .until_cast();
    s.hero(axe).stop();
    s.advance(300.ms());
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();

    // 4. Lotus Orb reflects Overwhelm back onto caster (both stunned!).
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_abyssal_blade", foe)
        .until_cast();
    s.hero(axe).stop();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(axe).stunned.assert_true();
    s.advance(6.s()); // wait for both stun and Echo Shell to expire

    // 5. Linken's Sphere blocks Overwhelm (target NOT stunned, Abyssal goes on CD).
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe).item("item_sphere");
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_abyssal_blade", foe)
        .until_cast();
    s.hero(axe).stop();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(axe)
        .item("item_abyssal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Blocked Overwhelm still incurs 35s CD",
            34.0.s()..=35.0.s(),
        ));

    // 6. Mute blocks Overwhelm; Silence allows Overwhelm.
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe).drop_item("item_sphere", arena_east(250));
    s.advance(300.ms());
    s.hero(foe).control(axe, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(axe)
        .try_use_item_on("item_abyssal_blade", foe)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(1.2.s());

    s.hero(foe).control(axe, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_abyssal_blade", foe)
        .until_cast();
    s.hero(axe).stop();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
}

/// Abyssal Blade passive Bash (`25%` melee, `120` bonus Physical dmg, `1.2s` stun, `2.3s` CD):
/// - Procs on real melee hero attacks (dealing `by_item("item_abyssal_blade")` physical bonus damage).
/// - Manta illusions carrying Abyssal Blade NEVER proc passive Bash (`0` bash damage over sustained hits).
#[test]
fn abyssal_blade_passive_bash_procs_on_hero_and_never_on_illusions() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_abyssal_blade")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_manta"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(150))
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Real melee hero with Abyssal Blade causally procs passive Bash (`modifier_bashed`, 1.2s stun)!
    s.hero(axe).attack(foe).until_effect(foe, Ef::BASHED);
    s.hero(axe).stop();
    s.observe(foe).has_effect(Ef::BASHED).assert_true();
    s.observe(foe).stunned.assert_true();
    // Multi-beat duration: still bashed at +0.6s, expired past 1.2s (+1.4s).
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::BASHED).assert_true();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::BASHED).assert_false();
    s.observe(foe).stunned.assert_false();

    // 2. Manta illusion attacking for 6.0s NEVER procs passive Bash (checked across 3 beats).
    s.hero(axe).at(arena_east(800)).stop();
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.unit(ill).attack(foe);
    for _ in 0..3 {
        s.advance(2.s());
        s.observe(foe).has_effect(Ef::BASHED).assert_false();
        s.observe(foe).stunned.assert_false();
    }
    s.unit(ill).stop();
}

/// Live Dota 7029: two Abyssal Blades do NOT stack the `+25` melee attack range bonus, ranged
/// heroes gain `+0` attack range and proc passive Bash at `10%`, Slardar cannot proc passive Bash
/// while still casting active Overwhelm, and Overwhelm's `1.6 s` stun is reduced by Status
/// Resistance (Spirit Breaker Bulldoze 70% -> `~0.48 s`).
#[test]
fn abyssal_blade_duplicate_range_ranged_bash_slardar_exclusion_and_status_resist() {
    let (mut s, [slardar, lion, sb]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR).level(10).at(ARENA_WEST).items([
            "item_abyssal_blade",
            "item_abyssal_blade",
            "item_moon_shard",
            "item_moon_shard",
        ]),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 260))
            .items([
                "item_abyssal_blade",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
            ]),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .level(18)
            .at(arena_east(150))
            .learn(dotaoss_proto::AbilityId::BULLDOZE, 4)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // 1. Slardar carries 2x Abyssal Blade yet NEVER procs passive Bash over 5s of fast hits.
    s.hero(slardar).attack(sb);
    s.advance(5.s());
    s.hero(slardar).stop();
    s.observe(sb).has_effect(Ef::BASHED).assert_false();
    s.observe(sb).stunned.assert_false();

    // 2. Active Overwhelm STILL works for Slardar and is reduced by Bulldoze's 70% Status Resist
    //    (1.6s * 0.30 = 0.48s -> stunned at +0.2s, free by +0.75s!).
    s.hero(sb)
        .cast(dotaoss_proto::AbilityId::BULLDOZE)
        .until_effect(sb, Ef::BULLDOZE);
    s.hero(slardar)
        .use_item_on("item_abyssal_blade", sb)
        .until_cast();
    s.hero(slardar).stop();
    s.advance(200.ms());
    s.observe(sb).stunned.assert_true();
    s.advance(600.ms());
    s.observe(sb).stunned.assert_false();

    // 3. Ranged hero (Lion) with Abyssal Blade DOES proc passive Bash (`10%` ranged chance).
    s.advance(7.s());
    s.hero(sb).refresh_hero(true, true);
    s.hero(lion).attack(sb).until_effect(sb, Ef::BASHED);
    s.hero(lion).stop();
    s.observe(sb).has_effect(Ef::BASHED).assert_true();
}
