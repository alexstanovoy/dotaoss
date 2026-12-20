//! Comprehensive parity tests for Dagon Level 3 (`item_dagon_3`).
//!
//! Verified against live Dota 7.42a (`build 7029`): upgrade combine (`item_dagon_2` +
//! `item_recipe_dagon`), `+8` all stats + `+220` HP + `+400` mana + `+120` cast range (`640 +
//! 120 = 760u` effective range), `600` magical nuke, `160` mana, `21s` CD (`16.8s` Octarine),
//! Kaya `+6%` Spell Amp, BKB `+60%` MR, zero innate spell lifesteal, does NOT charge enemy Magic
//! Stick, Linken's block & Lotus Orb reflect, controls, backpack/drop lifecycle, and cross-tier
//! Dagon 3 vs Dagon 1 cooldown check.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Upgrading `item_dagon_2` + `item_recipe_dagon` auto-combines into `item_dagon_3` (`+8` all
/// stats, `+220` HP -> `+380` total HP, `+400` mana -> `+496` total mana, `+120` cast range ->
/// `760u` effective range), stripped on backpack/drop.
#[test]
fn dagon_3_upgrade_combine_stats_and_cast_range() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_dagon_2"),
        Seat::dire(Hero::PUDGE).east(740), // inside 640 + 120 = 760u cast range
    ]);
    s.observe(pudge).item("item_dagon_2").has.assert_true();

    // Auto-combine with item_recipe_dagon -> item_dagon_3.
    s.hero(pudge).item("item_recipe_dagon");
    s.advance(0.1.s());
    s.observe(pudge).item("item_dagon_3").has.assert_true();
    s.observe(pudge).item("item_dagon_2").has.assert_false();

    // Pudge L1: 700 + 8*20 + 220 = 1080 HP; 267 + 8*12 + 400 = 763 mana;
    // armor: 13/6 + 8/6 = 21/6 = 3.5; dmg: 73 + 8 = 81.
    s.observe(pudge).max_hp.assert_eq(1080);
    s.observe(pudge).max_mana.assert_eq(763);
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(pudge).attack_damage.assert_eq(81);

    // 740u is within 640 + 120 = 760u effective range: casts instantly without walking!
    let m0 = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe(pudge).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "instant cast at 740u without walking",
            fixed!(0)..=fixed!(5),
        ),
    );
    s.observe_damage_since(m0, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data("600 * 0.73 = 438", 437..=439));

    // Backpack & drop strip stats.
    s.hero(pudge).backpack("item_dagon_3", 0);
    s.advance(0.1.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).max_mana.assert_eq(267);

    s.hero(pudge).unbackpack("item_dagon_3", 0);
    s.advance(6.2.s());
    s.observe(pudge).max_hp.assert_eq(1080);
    s.hero(pudge).drop_item("item_dagon_3", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_dagon_3").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
}

/// Dagon 3 nuke: `160` mana, `21s` CD (`16.8s` Octarine), `0` innate spell lifesteal, does NOT
/// charge enemy Magic Stick, scales with Kaya `+6%` Spell Amp (`636 * 0.73 = 464.3`), and is
/// mitigated by BKB `+60%` MR (`636 * 0.292 = 185.7`).
#[test]
fn dagon_3_nuke_mana_cd_spell_amp_bkb_and_no_lifesteal() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_dagon_3"),
        Seat::dire(Hero::PUDGE).east(300).items([
            "item_heart",
            "item_magic_stick",
            "item_black_king_bar",
        ]),
    ]);

    // 1. Cast at 300 HP / 300 mana: spends 160 mana (-> 140), heals 0 (no innate spell lifesteal),
    // puts item_dagon_3 on 21s CD, grants 0 Magic Stick charges (item, not ability).
    s.hero(pudge).set_vitals(Some(300), Some(300));
    let m0 = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m0, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data("600 * 0.73 = 438", 437..=439));
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("0 spell lifesteal from Dagon 3", 299..=302));
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("300 - 160 mana cost", 139..=141));
    s.observe(pudge)
        .item("item_dagon_3")
        .cooldown
        .assert_in(Interval::data("Dagon 3 21s CD", 20.6.s()..=21.0.s()));
    s.observe(foe).item("item_magic_stick").charges.assert_eq(0);

    // 2. Equip Kaya (+6% spell amp) + Octarine Core (20% CDR -> 16.8s CD): 600 * 1.06 * 0.73 = 464.28.
    s.hero(pudge)
        .refresh_hero(true, true)
        .item("item_kaya")
        .item("item_octarine_core");
    let m_kaya = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_kaya, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data("600 * 1.06 * 0.73 = 464.28", 464..=465));
    s.observe(pudge)
        .item("item_dagon_3")
        .cooldown
        .assert_in(Interval::data(
            "21s * 0.8 Octarine CDR = 16.8s",
            16.4.s()..=16.9.s(),
        ));

    // 3. Against BKB'd enemy (+60% MR -> 70.8% MR): 600 * 1.06 * 0.292 = 185.7.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data("600 * 1.06 * 0.292 = 185.7", 185..=187));
}

/// Shared `"dagon"` cooldown across Dagon tiers: casting `item_dagon_3` blocks an immediate
/// follow-up cast of `item_dagon` (`0` damage dealt in both `dotaoss` and live Dota 7029).
#[test]
fn dagon_3_shares_cooldown_with_dagon_1() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_dagon_3", "item_dagon"]),
        Seat::dire(Hero::PUDGE).east(300).item("item_heart"),
    ]);

    let m0 = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m0, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data("Dagon 3: 600 * 0.73 = 438", 437..=439));
    // Attempting to cast Dagon 1 immediately while Dagon 3 is on 21s shared CD is blocked (0 dmg).
    let m1 = s.checkpoint();
    s.hero(pudge)
        .try_use_item_on("item_dagon", foe)
        .allow_rejected();
    s.advance(0.15.s());
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon")
        .assert_eq(0);
}

/// Dagon 3 pops Linken's Sphere, reflects via Lotus Orb for full `600` magical damage, and
/// respects Mute/Silence/Root/no-mana controls.
#[test]
fn dagon_3_linkens_lotus_and_controls() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_dagon_3"),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_sphere", "item_lotus_orb", "item_manta"]),
    ]);

    // 1. Linken's Sphere blocks Dagon 3 (0 damage, pops Linken's CD).
    let m_link = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_link, foe)
        .by_item("item_dagon_3")
        .assert_eq(0);
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped (14s CD)",
            13.5.s()..=14.1.s(),
        ));

    // 2. Lotus Orb reflects Dagon 3 back at pudge (28% MR -> 432) AND primary hits foe (30.25% MR -> 418.5).
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_lotus, pudge)
        .by_item("item_dagon_3")
        .assert_in(Interval::data(
            "reflected Dagon 3 vs 28% MR: 600 * 0.72 = 432",
            431..=433,
        ));
    s.observe_damage_since(m_lotus, foe)
        .by_item("item_dagon_3")
        .assert_in(Interval::data(
            "primary Dagon 3 vs 30.25% MR: 600 * 0.6975 = 418.5",
            418..=420,
        ));

    // 3. Controls: Mute & insufficient mana (<160) block Dagon 3; Silence + Root allow it.
    s.hero(pudge)
        .refresh_hero(true, true)
        .set_vitals(None, Some(100));
    s.hero(pudge)
        .try_use_item_on("item_dagon_3", foe)
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_dagon_3")
        .cooldown
        .assert_eq(0.s());

    s.hero(pudge).set_vitals(None, Some(400)).mute(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item_on("item_dagon_3", foe)
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_dagon_3")
        .cooldown
        .assert_eq(0.s());

    s.advance(2.0.s());
    s.hero(pudge)
        .control(pudge, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(pudge).use_item_on("item_dagon_3", foe).until_cast();
    s.observe(pudge)
        .item("item_dagon_3")
        .cooldown
        .assert_in(Interval::data(
            "Dagon 3 cast under Silence+Root",
            20.6.s()..=21.0.s(),
        ));
}
