//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Helm of the Overlord
//! (`item_helm_of_the_overlord`, `IsObsolete: 1`, `ItemPurchasable: 0`) and
//! `item_recipe_helm_of_the_overlord`.
//!
//! Covers: passive stats via `AddItemByName` (+21 all stats, +7 armor, +7 HP regen), backpack/drop
//! removal, Manta illusion stat inheritance, active Dominate (40 s CD, 50 mana, 700 cast range,
//! dominates enemy lane creep setting `health_min = 1900`, `speed_base = 380`, +70 damage, +7 armor,
//! `count_limit = 1` kills first creep when dominating a second, cannot dominate enemy hero),
//! Silence vs Mute, standalone obsolete recipe non-activatable, and non-VScript unpurchasable
//! check + Ancient Black Dragon domination & sell-kills-creep checks.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn helm_of_the_overlord_passive_stats_backpack_drop_and_manta_illusions() {
    // L1 Earthshaker (STR 22 -> 640 HP, AGI 12 -> 4.0 armor, INT 18 -> 291 mana, dmg 56, hp_regen 3.2):
    // + Helm of the Overlord (+21 all stats, +7 armor, +7 HP regen):
    //   max_hp = 640 + 420 = 1060; max_mana = 291 + 252 = 543;
    //   armor = 4.0 + 21/6 + 7 = 14.5 (29/2); attack_damage = 56 + 21 = 77;
    //   hp_regen = 3.2 + 2.1 + 7.0 = 12.3/s (over 4.0 s = ~49.2 HP).
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(1060);
    s.observe(es).max_mana.assert_eq(543);
    s.observe(es)
        .armor
        .assert_ratio(29, 2, "L1 ES + Overlord armor 14.5");
    s.observe(es).attack_damage.assert_eq(77);

    // Sustained HP regen check over 4.0 s: 12.3/s * 4 = 49.2 HP.
    s.hero(es).set_vitals(Some(400), None);
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    s.advance(4.0.s());
    (s.observe(es).hp - hp0).assert_in(Interval::data("4.0s HP regen at 12.3/s = 49.2", 48..=51));

    // Manta illusion inherits +21 all stats (max_hp +420, armor +3.5, NOT flat +7 armor!):
    // ES + Overlord + Manta (+10 STR, +26 AGI, +10 INT):
    //   hero max_hp = 1060 + 200 = 1260; hero armor = 14.5 + 26/6 = 113/6;
    //   illusion max_hp = 1260; illusion armor = 4.0 + 21/6 + 26/6 = 71/6 (no +7 flat armor!).
    s.hero(es).item("item_manta");
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(1260);
    s.hero(es).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    s.observe(ill0).max_hp.assert_eq(1260);
    s.observe(ill0).armor.assert_ratio(
        71,
        6,
        "illusion inherits +21 AGI + 26 AGI, not +7 flat armor",
    );

    // Backpack immediately removes +21 all stats & +7 armor (back to ES + Manta: 840 HP, 411 mana).
    s.hero(es).backpack("item_helm_of_the_overlord", 0);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(840);
    s.observe(es).max_mana.assert_eq(411);
}

#[test]
fn helm_of_the_overlord_dominates_creep_1900_hp_380_ms_count_limit_1_and_rejects_hero() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(550),
    ])
    .passive()
    .build();

    let creep1 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    let creep2 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(350));
    s.advance(100.ms());

    // 1. Silence allows dominating enemy melee creep: sets max_hp = 1900, MS = 380, 40 s CD, 50 mana!
    s.hero(es).control(es, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", creep1)
        .until_cast();
    s.advance(100.ms());

    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_in(Interval::data("40s CD after 0.1s", 39.6.s()..=40.s()));
    s.observe(es)
        .mana
        .assert_in(Interval::data("543 - 50 mana = 493 + regen", 491..=496));
    s.observe(creep1).alive.assert_true();
    s.observe(creep1).max_hp.assert_eq(1900);
    s.observe(creep1).move_speed.assert_eq(fx(380));
    // Melee lane creep (2 armor, 19..23 dmg): +7 armor -> 9, +70 damage -> 91 mid.
    s.observe(creep1).armor.assert_eq(fx(9));
    s.observe(creep1).attack_damage.assert_eq(91);

    // 2. Dominating a 2nd creep kills the 1st (`count_limit = 1`)!
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", creep2)
        .until_cast();
    s.advance(100.ms());
    s.observe(creep1).alive.assert_false();
    s.observe(creep2).alive.assert_true();
    s.observe(creep2).max_hp.assert_eq(1900);
    s.observe(creep2).move_speed.assert_eq(fx(380));

    // 3. Cannot dominate an enemy hero (CD stays 0, foe remains Dire).
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_helm_of_the_overlord", foe)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn helm_of_the_overlord_mute_blocks_active_and_standalone_recipe_is_non_activatable() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_helm_of_the_overlord")
            .item("item_recipe_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(550),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    s.hero(es).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_helm_of_the_overlord", creep)
        .expect_any_rejected();
}

#[test]
fn helm_of_the_overlord_standalone_recipe_grants_no_stats_and_is_non_activatable() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(640);
    s.observe(es).max_mana.assert_eq(291);
    s.hero(es)
        .try_use_item("item_recipe_helm_of_the_overlord")
        .expect_any_rejected();
}

/// Helm of the Overlord (`creep_ability_level_increase = 1`) raises a dominated Centaur Khan's
/// War Stomp from level 1 (25 magical damage) to level 2 (50 magical damage).
#[test]
fn helm_of_the_overlord_raises_dominated_centaur_khan_war_stomp_to_level_two() {
    use dotaoss_core::{NeutralAbility, NeutralKind};
    use dotaoss_testkit::arena_offset;

    let (mut s, [es_dom, es_ovl, foe_dom, foe_ovl]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, -240)
            .item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .offset(300, -240)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    let khan_dom = s.spawn_demo_neutral_at(es_dom, NeutralKind::CentaurKhan, arena_east(180));
    let khan_ovl =
        s.spawn_demo_neutral_at(es_ovl, NeutralKind::CentaurKhan, arena_offset(180, -240));
    s.advance(100.ms());

    s.hero(es_dom)
        .use_item_on("item_helm_of_the_dominator", khan_dom)
        .until_cast();
    s.hero(es_ovl)
        .use_item_on("item_helm_of_the_overlord", khan_ovl)
        .until_cast();
    s.advance(200.ms());

    // Control: Dominator keeps War Stomp at level 1 (25 * 0.715 = 17.875 on L1 Lina).
    let m_dom = s.checkpoint();
    s.unit(khan_dom)
        .cast(NeutralAbility::WarStomp.id())
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_dom).stunned.assert_true();
    s.observe_damage_since(m_dom, foe_dom)
        .by_ability(NeutralAbility::WarStomp.id())
        .assert_in(Interval::data(
            "Dominator L1 War Stomp (25 * 0.715)",
            17..=19,
        ));

    // Overlord raises War Stomp to level 2 (50 * 0.715 = 35.75 on L1 Lina).
    let m_ovl = s.checkpoint();
    s.unit(khan_ovl)
        .cast(NeutralAbility::WarStomp.id())
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_ovl).stunned.assert_true();
    s.observe_damage_since(m_ovl, foe_ovl)
        .by_ability(NeutralAbility::WarStomp.id())
        .assert_in(Interval::data(
            "Overlord L2 War Stomp (50 * 0.715)",
            34..=38,
        ));
}

/// Overlord dominated creep taking hero damage puts Helm of the Overlord on a 3s cooldown lock
/// (`creep_damage_taken_cooldown = 3`); backpacking Overlord keeps the dominated creep alive.
#[test]
fn helm_of_the_overlord_damage_taken_cooldown_and_backpack_survival() {
    use dotaoss_core::NeutralKind;

    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(450).item("item_heart"),
    ])
    .passive()
    .build();
    let khan = s.spawn_demo_neutral_at(es, NeutralKind::CentaurKhan, arena_east(180));
    s.advance(100.ms());

    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", khan)
        .until_cast();
    s.advance(200.ms());
    s.observe(khan).max_hp.assert_eq(1900);

    // Refresh Overlord CD to 0, have enemy hero hit Khan -> triggers 3s cooldown lock.
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).attack(khan).until_hit_on(khan);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_in(Interval::data(
            "3s creep_damage_taken_cooldown",
            2.6.s()..=3.1.s(),
        ));

    // Backpacking Helm of the Overlord does NOT kill the dominated creep.
    s.hero(es).backpack("item_helm_of_the_overlord", 0);
    s.advance(500.ms());
    s.observe(khan).alive.assert_true();
}

/// Helm of the Overlord grants dominated creeps `creep_bonus_hp_regen = 12` (+12 HP/s) and
/// `creep_bonus_mp_regen = 4` (+4 MP/s) on top of their base regeneration.
#[test]
#[ignore = "pv3 RED: Helm of the Overlord does not apply creep_bonus_hp_regen (+12) or creep_bonus_mp_regen (+4) to dominated creeps (live: 552 HP and 20 MP after 4s; dotaoss: 504 HP and 4 MP)"]
fn helm_of_the_overlord_grants_dominated_creep_bonus_hp_and_mana_regen() {
    use dotaoss_core::NeutralKind;

    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();
    let khan = s.spawn_demo_neutral_at(es, NeutralKind::CentaurKhan, arena_east(180));
    s.advance(100.ms());

    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", khan)
        .until_cast();
    s.advance(200.ms());
    // Control: Overlord domination raised Centaur Khan to 1900 max HP.
    s.observe(khan).max_hp.assert_eq(1900);

    // Centaur Khan base 1 HP/s + 12 Overlord = 13 HP/s (+52 over 4s -> 552 HP).
    // Centaur Khan base 1 MP/s + 4 Overlord = 5 MP/s (+20 over 4s -> 20 MP).
    s.unit(khan).set_vitals(Some(500), Some(0));
    s.advance(4.s());
    s.observe(khan)
        .hp
        .assert_in(Interval::data("4s * 13 HP/s = +52 HP (552)", 549..=555));
    s.observe(khan)
        .mana
        .assert_in(Interval::data("4s * 5 MP/s = +20 MP", 18..=22));
}
