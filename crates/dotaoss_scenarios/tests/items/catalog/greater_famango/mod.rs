//! Comprehensive parity scenarios for Greater Healing Lotus (`item_greater_famango`,
//! Dota 7.42a build 7029).
//!
//! KV (`items.txt`): unpurchasable (`ItemPurchasable = 0`, `ItemCost = 0`), zero-cost
//! charge-consuming recipe (`item_recipe_greater_famango`: 2x `item_great_famango`,
//! `ItemRecipeConsumesCharges = 1`); 3x `item_greater_famango` + `item_cheese` ->
//! `item_block_of_cheese`.
//! Stackable up to `ItemStackableMax = 3`, `ItemPermanent = 0`, `ItemShareability =
//! ITEM_FULLY_SHAREABLE`, `IsTempestDoubleClonable = 0`, `ItemAllowCombineFromGround = 0`.
//! Active: `IMMEDIATE | NO_TARGET | OPTIONAL_UNIT_TARGET | DONT_RESUME_ATTACK`, `400` cast range
//! on allied hero, `5 s` CD shared under `"famango"`, restores `900` HP and `900` mana.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn greater_famango_self_use_restores_900_hp_and_mana_stacks_and_deletes_at_zero() {
    // L10 Tidehunter + 3x Energy Booster has >1380 max_hp and 1245 max_mana so +900 does not cap.
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_energy_booster")
            .item("item_energy_booster")
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // Two Greater Lotuses stack into 2 charges in a single slot.
    s.hero(tide)
        .item("item_greater_famango")
        .item("item_greater_famango");
    s.advance(100.ms());
    s.observe(tide)
        .item("item_greater_famango")
        .charges
        .assert_eq(2);

    // Self-use restores +900 HP and +900 mana, decrements charges 2 -> 1, starts 5 s CD.
    s.hero(tide).set_vitals(Some(200), Some(100));
    let hp0 = s.observe(tide).hp;
    s.hero(tide).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(tide).hp - hp0).assert_in(Interval::data("self +900 HP", 898..=904));
    s.observe(tide)
        .mana
        .assert_in(Interval::data("self 100 + 900 = 1000 mana", 998..=1004));
    s.observe(tide)
        .item("item_greater_famango")
        .charges
        .assert_eq(1);
    s.observe(tide)
        .item("item_greater_famango")
        .cooldown
        .assert_in(Interval::data("5 s CD after 100 ms", 4.5.s()..=5.1.s()));

    // Wait past 5 s CD and consume last charge -> item deleted cleanly.
    s.advance(5.2.s());
    s.hero(tide).set_vitals(Some(200), Some(100));
    let hp1 = s.observe(tide).hp;
    s.hero(tide).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(tide).hp - hp1).assert_in(Interval::data("second +900 HP", 898..=904));
    s.observe(tide)
        .mana
        .assert_in(Interval::data("second 100 + 900 = 1000 mana", 998..=1004));
    s.observe(tide)
        .item("item_greater_famango")
        .has
        .assert_false();
}

#[test]
fn greater_famango_charge_combine_from_great_famango_and_block_of_cheese_upgrade() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // 2x Great Healing Lotus auto-combine into 1x Greater Healing Lotus (consumes charges).
    s.hero(tide)
        .item("item_great_famango")
        .item("item_great_famango");
    s.advance(200.ms());
    s.observe(tide)
        .item("item_greater_famango")
        .has
        .assert_true();
    s.observe(tide)
        .item("item_greater_famango")
        .charges
        .assert_eq(1);
    s.observe(tide)
        .item("item_great_famango")
        .has
        .assert_false();

    // Adding 2 more Greater Healing Lotuses (total 3 charges) + Cheese -> Block of Cheese!
    s.hero(tide)
        .item("item_greater_famango")
        .item("item_greater_famango");
    s.advance(200.ms());
    s.observe(tide)
        .item("item_greater_famango")
        .charges
        .assert_eq(3);
    s.hero(tide).item("item_cheese");
    s.advance(200.ms());
    s.observe(tide)
        .item("item_royale_with_cheese")
        .has
        .assert_true();
    s.observe(tide)
        .item("item_greater_famango")
        .has
        .assert_false();
}

#[test]
fn greater_famango_ally_target_400_range_and_fully_shareable_handoff() {
    let (mut s, [caster, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_greater_famango")
            .item("item_greater_famango"),
        Seat::rad(HeroId::SVEN)
            .level(10)
            .east(320)
            .item("item_energy_booster")
            .item("item_energy_booster")
            .item("item_energy_booster"),
        Seat::dire(HeroId::LION).east(700),
    ])
    .passive()
    .build();

    // Casting on allied hero within 400 range restores +900 HP and +900 mana on ally, not caster.
    s.hero(caster).set_vitals(Some(200), Some(100));
    s.hero(ally).set_vitals(Some(200), Some(100));
    let ally_hp0 = s.observe(ally).hp;
    let caster_hp0 = s.observe(caster).hp;
    s.hero(caster)
        .use_item_on("item_greater_famango", ally)
        .until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data("ally +900 HP", 898..=904));
    s.observe(ally)
        .mana
        .assert_in(Interval::data("ally 100 + 900 = 1000 mana", 998..=1004));
    (s.observe(caster).hp - caster_hp0).assert_in(Interval::data("caster unchanged HP", 0..=4));

    // ITEM_FULLY_SHAREABLE: handing a fresh Greater Lotus to ally lets ally activate it.
    s.advance(5.2.s());
    s.hero(caster).item("item_greater_famango");
    s.hero(ally).at(arena_east(80));
    s.advance(100.ms());
    s.hero(caster).put_item("item_greater_famango", ally);
    s.advance(300.ms());
    s.observe(ally)
        .item("item_greater_famango")
        .has
        .assert_true();
    s.hero(ally).set_vitals(Some(200), Some(100));
    let ally_hp1 = s.observe(ally).hp;
    s.hero(ally).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - ally_hp1)
        .assert_in(Interval::data("shared Greater Lotus +900 HP", 898..=904));
    s.observe(ally)
        .mana
        .assert_in(Interval::data("shared Greater Lotus +900 mana", 998..=1004));
}

#[test]
fn greater_famango_shared_cooldown_mute_silence_and_break() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(10).items([
            "item_greater_famango",
            "item_famango",
            "item_energy_booster",
            "item_energy_booster",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // Consuming Greater Lotus while Silenced & Broken succeeds AND triggers 5 s shared CD
    // on Healing Lotus (`item_famango`, shared group "famango").
    s.hero(tide)
        .set_vitals(Some(200), Some(100))
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    let hp0 = s.observe(tide).hp;
    s.hero(tide).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(tide).hp - hp0).assert_in(Interval::data("silenced+broken +900 HP", 898..=904));
    // Read shared cooldown at +200ms (6 ticks): past live's 4-tick propagation and on its 0.1s grid.
    s.advance(100.ms());
    s.observe(tide)
        .item("item_famango")
        .cooldown
        .assert_eq_10hz(4_800.ms());

    // Mute blocks consumption (put rejected check last).
    s.advance(5.5.s());
    s.hero(tide)
        .item("item_greater_famango")
        .set_vitals(Some(200), Some(100))
        .mute(3.s());
    s.hero(tide)
        .try_use_item("item_greater_famango")
        .expect_any_rejected();
}

#[test]
fn greater_famango_not_cloned_by_arc_warden_tempest_double() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(AbilityId::TEMPEST_DOUBLE, 1)
            .items(["item_greater_famango", "item_boots"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(AbilityId::TEMPEST_DOUBLE, arena_east(150))
        .until_cast();
    s.advance(300.ms());
    let dbl = s.summoned_by_template(arc, "npc_dota_hero_arc_warden", 0);
    // Control: clonable Boots of Speed IS copied onto Tempest Double in both engines.
    s.observe(dbl).item("item_boots").has.assert_true();
    // Greater Healing Lotus has IsTempestDoubleClonable = 0: must NOT be copied.
    s.observe(dbl)
        .item("item_greater_famango")
        .has
        .assert_false();
}

#[test]
fn greater_famango_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(10).items([
            "item_greater_famango",
            "item_tpscroll",
            "item_ancient_janggo",
        ]),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(tide).refresh_hero(true, true);
    s.hero(tide).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(tide).use_item("item_ancient_janggo").until_cast();
    s.observe(tide)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(tide).use_item("item_greater_famango");
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: the single-charge Lotus is still held...
    s.observe(tide)
        .item("item_greater_famango")
        .has
        .assert_true();
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(tide).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order eats it right after the landing.
    s.observe(tide)
        .item("item_greater_famango")
        .has
        .assert_false();
}

/// Greater Healing Lotus receives S&Y restoration amp AND Aether Lens (+200 cast range) uniformly
/// on its 400u ally cast range (casts on 500u ally without walking; live 7029 omits cast-range bonuses).
#[test]
fn greater_famango_restoration_amp_and_aether_lens_extends_ally_range() {
    let (mut s, [tide, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(15).items([
            "item_greater_famango",
            "item_sange_and_yasha",
            "item_aether_lens",
            "item_soul_booster",
        ]),
        Seat::rad(HeroId::TIDEHUNTER)
            .east(500)
            .level(15)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(900)
            .level(18)
            .learn(dotaoss_proto::AbilityId::DOOM, 3)
            .item("item_skadi"),
    ])
    .passive()
    .build();

    // 1. Sange & Yasha (+20% restoration amp) on Greater Healing Lotus: 900 * 1.20 = 1080 HP + 900 mana!
    s.hero(tide).set_vitals(Some(200), Some(100));
    s.advance(100.ms());
    let hp_before = s.observe(tide).hp;
    s.hero(tide).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(tide).hp - hp_before).assert_in(Interval::data(
        "Greater Lotus with S&Y (+20% restoration amp) heals 1080 HP",
        1075..=1090,
    ));
    s.observe(tide).mana.assert_in(Interval::data(
        "Greater Lotus restores exact 900 mana (100 -> 1000, unaffected by HP amp)",
        995..=1010,
    ));

    // 2. Uniform cast-range bonus: Aether Lens extends 400u ally range to 600u (casts at 500u from ARENA_WEST).
    s.advance(5.2.s());
    s.hero(tide).item("item_greater_famango");
    s.hero(ally).set_vitals(Some(200), Some(100));
    let ally_hp_before = s.observe(ally).hp;
    s.hero(tide)
        .use_item_on("item_greater_famango", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(tide)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-greater-famango-ally-range-ignores-aether-lens",
            "Aether Lens extends Greater Healing Lotus ally range to 600u (live 7029 walks to 400u)",
        )
        .assert_eq(ARENA_WEST);
    (s.observe(ally).hp - ally_hp_before)
        .assert_in(Interval::data("Ally receives 900 HP", 895..=910));
}
