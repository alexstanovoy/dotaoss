//! Dota 7.42a (`build 7029`) parity tests for Aghanim's Blessing (`item_ultimate_scepter_2`)
//! and its recipe (`item_recipe_ultimate_scepter_2`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

mod legacy_non_vscript;

#[test]
fn ultimate_scepter_2_auto_consumes_drops_stats_frees_slot_grants_permanent_scepter_and_survives_dispel_and_break()
 {
    // Aghanim's Blessing = Aghanim's Scepter (4200) + Recipe (1600) = 5800g:
    // - Immediately consumed on assembly: BOTH Scepter & Recipe vanish (inventory slot freed!).
    // - Grants 0 stats: Scepter's +10 all stats (+200 HP, +1.67 armor, +120 mana) + 175 HP + 175 mana are LOST!
    // - Permanently grants Scepter upgrade (Lion Finger of Death L1: +100 damage 570->670 AND 325 AoE splash!).
    // - Survives Basic Dispel, Strong Dispel, Mute, and Break; carrying a 2nd Scepter adds stats cleanly without doubling!
    let (mut s, [lion, es1, es2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)]),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(400)
            .item(ItemId::HEART),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(580)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Baseline L6 Lion stats: max_hp = 800, max_mana = 507, armor = 53/12 (4.4167)!
    // 1. Baseline control (no Scepter): Finger L1 deals 570 * 0.7275 = 414.68 to es1 and 0 to es2!
    let m0 = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, es1)
        .until_damage_on(es1);
    s.observe_damage_since(m0, es1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Clean Finger L1: 570 * 0.7275 = 414.68",
            414..=415,
        ));
    s.observe_damage_since(m0, es2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);

    // 2. Equip Aghanim's Scepter: gains +10 all stats + 175 HP (+375 HP -> 1175) & +175 mana (+295 -> 802) & +10/6 armor (73/12)!
    s.hero(lion).item("item_ultimate_scepter");
    s.observe(lion)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(1175);
    s.observe(lion).max_mana.assert_eq(802);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(73, 12));

    // 3. Add `item_recipe_ultimate_scepter_2` -> consumes BOTH Scepter and Recipe, frees inventory,
    //    drops ALL Scepter stats back to baseline (800 HP, 507 mana, 53/12 armor)!
    s.hero(lion).item("item_recipe_ultimate_scepter_2");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_recipe_ultimate_scepter_2")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_ultimate_scepter_2")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(800);
    s.observe(lion).max_mana.assert_eq(507);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(53, 12));

    // 4. Permanent Scepter upgrade active even with empty inventory & survives Strong Dispel + Mute + Break!
    s.dispel(lion, true, true);
    s.hero(lion)
        .refresh_hero(true, true)
        .mute(2.s())
        .break_passives(2.s());
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, es1)
        .until_damage_on(es1);
    s.advance(100.ms());
    s.observe_damage_since(m1, es1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Aghanim's Blessing Finger L1: (570+100) * 0.7275 = 487.43",
            487..=488,
        ));
    s.observe_damage_since(m1, es2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Aghanim's Blessing Finger L1 AoE splash hits es2 (180u <= 325u) for 487.43",
            487..=488,
        ));

    // 5. Carrying a fresh Scepter AFTER consuming Blessing adds stats (+375 HP, +295 mana) without doubling +100 dmg!
    s.advance(2.s());
    s.hero(lion)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.observe(lion).max_hp.assert_eq(1175);
    s.observe(lion).max_mana.assert_eq(802);
    let m2 = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, es1)
        .until_damage_on(es1);
    s.observe_damage_since(m2, es1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Blessing + carried Scepter does not double +100 Finger dmg (still 487.43)",
            487..=488,
        ));
}

/// Live Dota 7029: a Scepter-granted active ability (Lina Flame Cloak) unlocked by consuming
/// Aghanim's Blessing persists across hero death and Aegis reincarnation.
#[test]
fn ultimate_scepter_2_granted_active_ability_persists_across_aegis_reincarnation() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(12)
            .items(["item_ultimate_scepter", "item_aegis"]),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(lina).item("item_recipe_ultimate_scepter_2");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(lina).ability(Ab::FLAME_CLOAK).level.assert_eq(1);

    // Pop Aegis via lethal suicide -> Flame Cloak remains learned and castable after reincarnation.
    s.hero(lina).suicide();
    s.advance(5.5.s());
    s.observe(lina).alive.assert_true();
    s.observe(lina).ability(Ab::FLAME_CLOAK).level.assert_eq(1);
    s.hero(lina)
        .cast(Ab::FLAME_CLOAK)
        .until_effect(lina, dotaoss_proto::EffectId::LINA_FLAME_CLOAK);
    s.observe(lina)
        .has_effect(dotaoss_proto::EffectId::LINA_FLAME_CLOAK)
        .assert_true();
}
