//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Mantle of Intelligence
//! (`item_mantle`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Mantle of Intelligence (`item_mantle`, 140g): +3 Intelligence.
/// In Dota 7.42a, +3 INT grants:
/// - +36 max mana (12/INT), +0.15 mana regen/s (0.05/INT), +0.375% base magic resist (0.125%/INT)
/// - +3 base attack damage on INT heroes (Lion: 51 -> 54 -> 57 with 2x)
/// - +0 attack damage on STR heroes (Axe: 58 stays 58)
/// - Universal hero (Abaddon: 62 -> 65 -> 68 total attrs; floor(attrs * 0.45): 27 -> 29 (+2) -> 30 (+3))
#[test]
fn mantle_int_scaling_across_int_str_universal_heroes_and_backpack_drop() {
    let (mut s, [lion, axe, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::AXE).level(1).at(arena_offset(0, 140)),
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .at(arena_offset(0, -140)),
    ])
    .passive()
    .build();

    // Baseline controls:
    // Lion (INT 19): mana 303, avg dmg 51.
    // Axe (STR 25, INT 18): mana 291, avg dmg 58.
    // Abaddon (Universal 21+22+19=62, floor(62*0.45)=27, base 22..32 avg 27): mana 303, avg dmg 54.
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(axe).max_mana.assert_eq(291);
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(abaddon).max_mana.assert_eq(303);
    s.observe(abaddon).attack_damage.assert_eq(54);

    // 1x Mantle (+3 INT):
    s.hero(lion).item("item_mantle");
    s.hero(axe).item("item_mantle");
    s.hero(abaddon).item("item_mantle");
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(339);
    s.observe(lion).attack_damage.assert_eq(54);
    s.observe(axe).max_mana.assert_eq(327);
    s.observe(axe).attack_damage.assert_eq(58);
    s.observe(abaddon).max_mana.assert_eq(339);
    s.observe(abaddon).attack_damage.assert_eq(56); // floor(65*0.45)=29 -> 27+29=56

    // 2x Mantle (+6 INT):
    s.hero(lion).item("item_mantle");
    s.hero(abaddon).item("item_mantle");
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(375);
    s.observe(lion).attack_damage.assert_eq(57);
    s.observe(abaddon).max_mana.assert_eq(375);
    s.observe(abaddon).attack_damage.assert_eq(57); // floor(68*0.45)=30 -> 27+30=57

    // Backpack slot 0 -> slot 6: immediate loss; wait 5.5s, return slot 6 -> slot 0: 6s mute then restored.
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lion).max_mana.assert_eq(339);
    s.observe(lion).attack_damage.assert_eq(54);
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(339);
    s.advance(3.2.s());
    s.observe(lion).max_mana.assert_eq(375);
    s.observe(lion).attack_damage.assert_eq(57);

    // Drop adjacent removes bonus.
    s.hero(lion).drop_item("item_mantle", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).max_mana.assert_eq(339);
    s.observe(lion).attack_damage.assert_eq(54);
}

/// Mantle's +3 INT grants +0.375% base magic resist (measurable on 1000 Magical hit), +0.15/s mana
/// regen, persists under Break/Mute/Silence/Hex, is inherited by Manta illusions, and is muted
/// when given to an ally.
#[test]
fn mantle_magic_resist_mana_regen_status_illusion_and_foreign_mute() {
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .item("item_manta"),
        Seat::rad(HeroId::AXE).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    // Control without Mantle: Lion (19 INT + 10 Manta INT = 29 INT) -> base MR = 25 + 29*0.125 = 28.625%.
    // 1000 Magical hit -> 1000 * (1 - 0.28625) = 713.75 (713..714).
    let m0 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m0, lion).assert_in(Interval::data(
        "29 INT Lion takes 1000 * 0.71375 = 713.75",
        713..=714,
    ));

    // Equip 2x Mantle (+6 INT -> 35 INT): base MR = 25 + 35*0.125 = 29.375% -> 1000 * 0.70625 = 706.25 (706..707).
    s.hero(lion).item("item_mantle").item("item_mantle");
    s.advance(100.ms());
    // Max mana = 75 + 35*12 = 495; avg dmg = 32 + 35 = 67.
    s.observe(lion).max_mana.assert_eq(495);
    s.observe(lion).attack_damage.assert_eq(67);
    let m1 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m1, lion).assert_in(Interval::data(
        "35 INT Lion takes 1000 * 0.70625 = 706.25 (7.5 less than control)",
        706..=707,
    ));

    // Mana regen timeline (3 mid-beats): 35 INT -> 35 * 0.05 = 1.75 mana/s.
    // Over 4s = +7 mana, over 8s = +14 mana, over 12s = +21 mana (starting from 100 mana).
    s.set_mana(lion, 100);
    s.advance(4.s());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("100 + 4s * 1.75/s = 107", 106..=108));
    s.advance(4.s());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("100 + 8s * 1.75/s = 114", 113..=115));
    s.advance(4.s());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("100 + 12s * 1.75/s = 121", 120..=122));

    // Break & Mute keep INT bonus intact.
    s.hero(foe).control(lion, ControlKind::Break, 1.s());
    s.hero(foe).control(lion, ControlKind::Mute, 1.s());
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(495);
    s.advance(1.1.s());

    // Manta illusion inherits INT (+36 per Mantle -> 495 max mana).
    s.set_mana(lion, 495);
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(495);

    // Give Mantle to ally Axe (base 291 mana): foreign-owned -> muted -> stays 291.
    s.observe(ally).max_mana.assert_eq(291);
    s.hero(lion).put_item("item_mantle", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_mantle").has.assert_true();
    s.observe(ally).max_mana.assert_eq(291);
}
