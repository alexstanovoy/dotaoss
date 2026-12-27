//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Heaven's Halberd
//! (`item_heavens_halberd`) and its paid recipe (`item_recipe_heavens_halberd`).

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn heavens_halberd_recipe_combine_passive_stats_and_melee_ranged_3s_disarm() {
    // Heaven's Halberd (`item_heavens_halberd`, cost 2400):
    //   Recipe: item_ogre_axe (1000) + item_helm_of_iron_will (975) +
    //           item_recipe_heavens_halberd (425) = 2400.
    //   Passive: +12 STR (+240 HP, +1.2 HP regen), +4.5 armor, +4.5 HP regen (total +5.7 HP regen).
    //   Active (`CD 15s`, `mana 50`, `cast_range 500`): disarms BOTH melee AND ranged targets for 3.0s.
    // Lion L1: base HP 560, Armor 3.0, HP regen 2.3/s.
    //   + Halberd: HP 800 (+240), Armor 7.5 (+4.5), HP regen 8.0/s (+40 over 5s).
    let (mut s, [lion, melee_foe, ranged_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::SVEN).level(1).east(300),
        Seat::dire(HeroId::SNIPER).level(1).east(450),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_heavens_halberd");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_heavens_halberd")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).armor.assert_eq(Fixed::from_int(3));

    // Combine Ogre Axe + Helm of Iron Will + Recipe -> Heaven's Halberd.
    s.hero(lion)
        .item("item_ogre_axe")
        .item("item_helm_of_iron_will");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_heavens_halberd")
        .has
        .assert_true();
    s.observe(lion)
        .item("item_recipe_heavens_halberd")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(800);
    s.observe(lion).armor.assert_in(Interval::data(
        "Lion L1 (3.0) + Halberd (+4.5) = 7.5 armor",
        Fixed::from_ratio(748, 100)..=Fixed::from_ratio(752, 100),
    ));

    // Passive HP regen: (2.3 + 1.2 + 4.5) = 8.0/s -> +40 over 5s from 300 -> 340.
    s.set_hp(lion, 300);
    s.advance(5.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "Lion L1 + Halberd HP regen: 8.0/s * 5s from 300 = 340",
        339..=341,
    ));

    // Disarm melee target (Sven): 50 mana cost, 15s CD, lasts 3.0s (active at 2.2s, gone at 3.3s).
    s.hero(lion)
        .use_item_on("item_heavens_halberd", melee_foe)
        .until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Halberd 50 mana cost: 303 - 50 = 253",
        252..=255,
    ));
    s.observe(lion)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data("Halberd 15s CD", 14.5.s()..=15.0.s()));
    s.observe(melee_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.observe(melee_foe).disarmed.assert_true();
    s.advance(2.2.s());
    s.observe(melee_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.advance(1.1.s());
    s.observe(melee_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_false();

    // Disarm ranged target (Sniper): also 3.0s in 7.42a (active at 2.2s, gone at 3.3s).
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_heavens_halberd", ranged_foe)
        .until_cast();
    s.observe(ranged_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.advance(2.2.s());
    s.observe(ranged_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.advance(1.1.s());
    s.observe(ranged_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_false();
}

#[test]
fn heavens_halberd_strong_dispel_linkens_lotus_and_illusion() {
    // 1. Blocked by Linken's Sphere (pops Linken's, no disarm).
    // 2. Reflected by Lotus Orb (BOTH target AND caster get disarmed!).
    // 3. Survives basic dispel (`SPELL_DISPELLABLE_YES_STRONG`); removed by strong dispel.
    // 4. Manta illusion inherits +12 STR (+240 HP) and excludes raw +4.5 armor.
    let (mut s, [lion, linkens_foe, lotus_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Halberd (no disarm, Linken's goes on CD).
    s.hero(lion)
        .use_item_on("item_heavens_halberd", linkens_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(linkens_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_false();
    s.observe(linkens_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere popped by Halberd",
            13.0.s()..=14.0.s(),
        ));

    // 2. Lotus Orb reflects Halberd back onto caster (BOTH lotus_foe AND lion get disarmed!).
    s.hero(lion).refresh();
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_heavens_halberd", lotus_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(lotus_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.observe(lion)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();

    // 3. Basic dispel does NOT remove Halberd; strong dispel DOES remove it.
    s.dispel(lotus_foe, false, false);
    s.advance(100.ms());
    s.observe(lotus_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.dispel(lotus_foe, true, false);
    s.advance(100.ms());
    s.observe(lotus_foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_false();

    // 4. Manta illusion inherits +12 STR (+240 HP -> 560+200+240 = 1000 HP) and excludes raw +4.5 armor (7.333).
    s.hero(lion).item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1000);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion excludes Halberd raw +4.5 armor (44/6 = 7.333)",
        Fixed::from_ratio(731, 100)..=Fixed::from_ratio(736, 100),
    ));
}

#[test]
fn heavens_halberd_applies_dormant_modifier_through_bkb_and_wakes_after_bkb() {
    // Live Dota 7.42a (`7029`): casting Heaven's Halberd onto a Debuff-Immune (BKB) enemy
    // applies `modifier_heavens_halberd_debuff` as a dormant modifier (`has_effect=true`,
    // `disarmed=false` while BKB holds). If BKB expires before the 3.0s disarm ends, the disarm
    // wakes up (`disarmed=true`).
    // Control: casting Halberd on a non-BKB enemy disarms immediately.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control: non-BKB cast applies Halberd disarm immediately.
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.observe(foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.observe(foe).disarmed.assert_true();
    s.dispel(foe, true, false);
    s.hero(lion).refresh();
    s.advance(100.ms());

    // Activate BKB (9s first use), wait 7.5s (1.5s BKB left), then cast Halberd (3.0s duration):
    // While BKB still active (+0.5s): modifier is present (dormant), NOT disarmed yet.
    // After BKB expires (+2.0s): remaining ~1.0s of Halberd wakes up and disarms foe!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.5.s());
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.observe(foe).disarmed.assert_false();

    s.advance(1.5.s());
    s.observe(foe).debuff_immune.assert_false();
    s.observe(foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();
    s.observe(foe).disarmed.assert_true();
}

#[test]
fn heavens_halberd_silence_allows_mute_blocks_and_duplicate_shares_cooldown() {
    // 1. Silenced hero CAN still cast Heaven's Halberd; duplicate copy shares `"halberd"` CD
    //    and stacks raw +12 STR (+480 HP total) & +4.5 armor (+9.0 total).
    // 2. Muted hero CANNOT cast Heaven's Halberd.
    let (mut s, [lion, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heavens_halberd")
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    // Two Halberds stack STR (+24 -> +480 HP = 1040) and armor (+9.0 -> 12.0).
    s.observe(lion).max_hp.assert_eq(1040);
    s.observe(lion).armor.assert_eq(Fixed::from_int(12));

    // Silenced -> can cast first Halberd; second Halberd shares CD `"halberd"` (rejected).
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe1)
        .until_cast();
    s.observe(foe1).disarmed.assert_true();
    s.hero(lion)
        .try_use_item_on("item_heavens_halberd", foe2)
        .expect_any_rejected();
    s.observe(foe2).disarmed.assert_false();

    // Muted after refresh -> blocked (hard-stopping check last).
    s.hero(lion).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_heavens_halberd", foe2)
        .expect_any_rejected();
    s.observe(foe2).disarmed.assert_false();
}

#[test]
fn heavens_halberd_recipe_non_activatable() {
    // Standalone `item_recipe_heavens_halberd` cannot be activated.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_heavens_halberd"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_heavens_halberd")
        .has
        .assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_heavens_halberd")
        .expect_any_rejected();
}

#[test]
fn heavens_halberd_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`UNIT_TARGET` (enemy)): the item stays unused mid-channel and the caster
    // teleports, then the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heavens_halberd")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(450),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.observe(lion)
        .item("item_heavens_halberd")
        .cooldown
        .assert_in(Interval::data(
            "Heaven's Halberd 15s cooldown starts at once outside a channel",
            14.9.s()..=15.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_heavens_halberd", foe);
    s.advance(800.ms());
    s.observe(lion)
        .item("item_heavens_halberd")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn heavens_halberd_upgrades_to_skypiercer_and_shares_halberd_cooldown() {
    // Heaven's Halberd + Sange + Talisman of Evasion + Recipe upgrades into Skypiercer,
    // and Heaven's Halberd shares the `"halberd"` cooldown group with Skypiercer.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::SVEN).level(1).east(300),
    ])
    .passive()
    .build();

    s.hero(lion)
        .item("item_sange")
        .item("item_talisman_of_evasion")
        .item("item_recipe_skypiercer");
    s.advance(200.ms());
    s.observe(lion).item("item_skypiercer").has.assert_true();
    s.observe(lion)
        .item("item_heavens_halberd")
        .has
        .assert_false();

    // Carrying both Skypiercer and a second Heaven's Halberd shares the `"halberd"` cooldown.
    s.hero(lion).item("item_heavens_halberd");
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data("shared halberd 15s CD", 14.5.s()..=15.0.s()));
}
