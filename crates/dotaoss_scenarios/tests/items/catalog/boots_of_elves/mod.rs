//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Band of Elvenskin (`item_boots_of_elves`).
//!
//! Covers: +6 AGI on AGI/STR/INT/Universal heroes, equip & unequip, stacking multiple copies,
//! attack-speed cadence delta, backpack swap + 6 s mute CD (+ RED for immediate active->backpack->active
//! mute), drop & non-shareable ally mute, Break/Mute invariance, and Manta Style illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn boots_of_elves_grants_six_agility_across_primary_attributes_and_stacks() {
    // AGI hero Sniper (L1 AGI 27 -> armor 4.5, dmg 13..19 + 27 = 43 mid).
    // +1 Band (+6 AGI -> 33): armor 5.5, dmg 49.
    // +2 Bands (+12 AGI -> 39): armor 6.5, dmg 55.
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(sniper)
        .armor
        .assert_ratio(9, 2, "L1 Sniper base armor 27/6");
    s.observe(sniper).attack_damage.assert_eq(43);

    s.hero(sniper).item("item_boots_of_elves");
    s.advance(100.ms());
    s.observe(sniper)
        .armor
        .assert_ratio(11, 2, "L1 Sniper + 1 Band armor 33/6");
    s.observe(sniper).attack_damage.assert_eq(49);

    s.hero(sniper).item("item_boots_of_elves");
    s.advance(100.ms());
    s.observe(sniper)
        .armor
        .assert_ratio(13, 2, "L1 Sniper + 2 Bands armor 39/6");
    s.observe(sniper).attack_damage.assert_eq(55);
}

#[test]
fn boots_of_elves_non_agi_and_universal_damage_scaling() {
    // STR hero Earthshaker (L1 AGI 12, base armor 2 -> 4.0 armor, dmg 29..39 + 22 = 56 mid):
    //   +1 Band (+6 AGI -> 18) -> 5.0 armor, +0 damage (stays 56).
    // Universal hero Abaddon (L1 STR 21, AGI 22, INT 19 -> total 62, armor -1 + 22/6 = 8/3):
    //   +1 Band (+6 AGI -> total 68) -> armor -1 + 28/6 = 11/3, dmg 27 + 68*0.45 = 57.6 (57..=58).
    let (mut s, [shaker, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::ABADDON).east(500),
    ])
    .passive()
    .build();

    s.observe(shaker).armor.assert_eq(fx(4));
    s.observe(shaker).attack_damage.assert_eq(56);
    s.observe(abaddon)
        .armor
        .assert_ratio(8, 3, "L1 Abaddon base armor -1 + 22/6");

    s.hero(shaker).item("item_boots_of_elves");
    s.hero(abaddon).item("item_boots_of_elves");
    s.advance(100.ms());

    s.observe(shaker).armor.assert_eq(fx(5));
    s.observe(shaker).attack_damage.assert_eq(56);
    s.observe(abaddon)
        .armor
        .assert_ratio(11, 3, "L1 Abaddon + Band armor -1 + 28/6");
    s.observe(abaddon)
        .attack_damage
        .assert_in(Interval::data("Universal +6 AGI floor/round", 57..=58));
}

#[test]
fn boots_of_elves_backpack_mute_drop_ally_mute_and_break_mute_invariance() {
    let (mut s, [sniper, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_boots_of_elves"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 120),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();

    // Active slot 0: +6 AGI active.
    s.observe(sniper)
        .armor
        .assert_ratio(11, 2, "active Band armor");
    s.observe(sniper).attack_damage.assert_eq(49);

    // Break & Mute do not disable passive Band of Elvenskin stats.
    s.hero(sniper).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(sniper).broken.assert_true();
    s.observe(sniper).muted.assert_true();
    s.observe(sniper)
        .armor
        .assert_ratio(11, 2, "Band unaffected by Break/Mute");
    s.observe(sniper).attack_damage.assert_eq(49);
    s.advance(2.2.s());

    // Move to backpack (slot 6): immediately loses +6 AGI.
    // Wait > 5s so even legacy 7.38 backpack grace has elapsed, then swap back: 6s mute applies.
    s.hero(sniper)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(sniper)
        .armor
        .assert_ratio(9, 2, "backpacked Band loses armor");
    s.observe(sniper).attack_damage.assert_eq(43);

    // Move back to active slot 0 outside fountain: 6s backpack mute CD keeps stats off, then restores.
    s.hero(sniper)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(2.s());
    s.observe(sniper)
        .armor
        .assert_ratio(9, 2, "Band muted at 2s of 6s backpack CD");
    s.advance(4.5.s());
    s.observe(sniper)
        .armor
        .assert_ratio(11, 2, "Band restored after 6s backpack CD");
    s.observe(sniper).attack_damage.assert_eq(49);

    // Give to ally: non-shareable item owned by Sniper is muted on ally (Earthshaker stays 4.0 armor).
    s.hero(sniper).put_item("item_boots_of_elves", ally);
    s.advance(600.ms());
    s.observe(sniper)
        .item("item_boots_of_elves")
        .has
        .assert_false();
    s.observe(sniper)
        .armor
        .assert_ratio(9, 2, "Sniper lost Band after giving to ally");
    s.observe(ally)
        .item("item_boots_of_elves")
        .has
        .assert_true();
    s.observe(ally).armor.assert_eq(fx(4));

    // Drop on ground immediately removes item from bag.
    s.hero(ally)
        .drop_item("item_boots_of_elves", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally)
        .item("item_boots_of_elves")
        .has
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: a Band moved active->backpack->active after 0.1 s is muted for 6 s on live 7029 (armor 4.5 at +2 s while the acquired-into-backpack control Band swapped in at the same tick is unmuted at 5.5), whereas dotaoss grants the 5 s first-backpack-entry grace to the bounced Band too (armor 5.5)"]
fn boots_of_elves_manual_active_to_backpack_bounce_still_triggers_six_second_mute() {
    // `arrival` fills its 6 active slots first, so its Band is acquired straight into backpack
    // slot 6: swapping that Band in within the acquisition grace is NOT muted in either engine.
    // `bounce` acquires its Band in active slot 0 and bounces it through the backpack instead.
    let (mut s, [bounce, arrival, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_boots_of_elves"),
        Seat::rad(HeroId::SNIPER)
            .offset(0, 200)
            .item("item_gauntlets")
            .item("item_mantle")
            .item("item_ring_of_regen")
            .item("item_sobi_mask")
            .item("item_blight_stone")
            .item("item_magic_stick")
            .item("item_boots_of_elves"),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();

    // L1 Sniper armor 27/6 = 4.5; +6 AGI Band = 5.5.
    s.observe(bounce)
        .armor
        .assert_ratio(11, 2, "Band acquired in an active slot");
    s.observe(arrival)
        .armor
        .assert_ratio(9, 2, "Band acquired into the backpack");
    s.hero(bounce)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());
    s.observe(bounce)
        .armor
        .assert_ratio(9, 2, "bounced Band in the backpack");

    // Both Bands enter active slot 0 on the same tick.
    s.hero(bounce)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.hero(arrival)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(2.s());
    s.observe(arrival).armor.assert_ratio(
        11,
        2,
        "control: acquired-into-backpack Band swapped in within grace is unmuted",
    );
    s.observe(bounce)
        .armor
        .assert_ratio(9, 2, "bounced Band muted at 2 s of the 6 s backpack CD");
}

#[test]
fn boots_of_elves_manta_illusion_inherits_agility_stats() {
    // L10 Sniper: base AGI = 27 + 9*3.2 = 55.8; Manta (+26 AGI) + Band (+6 AGI) = 87.8 -> armor ~14.63.
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_boots_of_elves"),
        Seat::dire(HeroId::EARTHSHAKER).east(700),
    ])
    .passive()
    .build();

    s.observe(sniper).armor.assert_in(Interval::data(
        "L10 Sniper + Manta + Band armor ~14.63",
        fx(14)..=fx(15),
    ));

    s.hero(sniper).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sniper, 0);
    s.observe(ill).armor.assert_in(Interval::data(
        "Illusion inherits Manta + Band AGI armor ~14.63",
        fx(14)..=fx(15),
    ));
}

#[test]
fn boots_of_elves_increases_attack_speed_cadence() {
    // Hit ranged L1 Lina (3.5 armor, mult = 1 - 0.21/1.21 = 0.82645, ZERO innate damage block!).
    // L1 Earthshaker (BAT 1.7, base AS 100, AGI 12 -> 112 IAS -> 1.518s/hit, 51..61 raw -> 42..51/hit)
    // vs +3x Band (+18 AGI -> 130 IAS -> 1.308s/hit, same 51..61 raw).
    // Both start facing target at 80 u (zero turn/walk delay). Count from the first landed hit
    // on target_b, then advance 4.20s:
    // - Control Shaker: 1st hit ~0.06s after target_b's 1st hit, +2 follow-ups (3.04s) -> 3 hits (next ~4.61s).
    // - 3x Band Shaker: 1st hit + 3 follow-ups (1.31s, 2.62s, 3.92s) -> 4 hits (next ~5.23s).
    let (mut s, [shaker_ctrl, shaker_fast, target_a, target_b]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).held().no_auto_attack(),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 260)
            .item("item_boots_of_elves")
            .item("item_boots_of_elves")
            .item("item_boots_of_elves")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(80)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(80, 260)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(shaker_ctrl).face_toward(target_a);
    s.hero(shaker_fast).face_toward(target_b);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(shaker_ctrl).attack(target_a);
    s.hero(shaker_fast).attack(target_b).until_hit_on(target_b);
    s.advance(4.2.s());
    s.hero(shaker_ctrl).stop();
    s.hero(shaker_fast).stop();

    s.observe_damage_since(mark, target_a)
        .by_attack()
        .assert_in(Interval::data(
            "3 control Shaker hits on L1 Lina",
            125..=155,
        ));
    s.observe_damage_since(mark, target_b)
        .by_attack()
        .assert_in(Interval::data(
            "4 Shaker hits with 3x Band AS on L1 Lina",
            168..=205,
        ));
}
