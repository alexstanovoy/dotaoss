//! Non-VScript tests for `item_tango_single`: tree-eating (VScript exporter `OrderIr::UseItemPoint`
//! lacks `DOTA_UNIT_TARGET_TREE` -> `DOTA_UNIT_ORDER_CAST_TARGET_TREE` lowering) and shop
//! unpurchasable/unsellable rules (the Tempest Double check is oracle-verified in `mod.rs`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, Order, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item, offset,
};

#[test]
fn tango_single_eats_planted_ironwood_tree_for_double_duration_and_survives_hero_damage() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_branches")
            .item("item_tango_single"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    let tree_spot = arena_east(120);
    s.hero(lina)
        .use_item_on("item_branches", tree_spot)
        .until_cast();
    s.advance(100.ms());

    s.hero(lina).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_tango_single", tree_spot)
        .until_cast();
    s.advance(200.ms());

    s.observe(lina).item("item_tango_single").has.assert_false();
    s.observe(lina).has_effect(Ef::TANGO_HEAL).assert_true();

    // Hero damage does NOT cancel Tango regen.
    s.hero(foe).hit(lina, 20, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lina).has_effect(Ef::TANGO_HEAL).assert_true();

    // Regen over 10s: (2.35 base + 3.5 tango) * 10 = 58.5 HP.
    let hp_t0 = s.observe(lina).hp;
    s.advance(10.s());
    (s.observe(lina).hp - hp_t0).assert_in(Interval::data(
        "10s * (2.35 base + 3.5 tango) = 58.5 HP",
        57..=60,
    ));
    s.observe(lina).has_effect(Ef::TANGO_HEAL).assert_true();

    // Past regular 16s duration (at ~20s): still active (Ironwood Tree doubles to 32s).
    s.advance(10.s());
    s.observe(lina).has_effect(Ef::TANGO_HEAL).assert_true();

    // Past 32s total: expired.
    s.advance(13.s());
    s.observe(lina).has_effect(Ef::TANGO_HEAL).assert_false();
}

#[test]
fn tango_single_allowed_while_silenced_blocked_while_muted() {
    let (mut s, [lina_sil, lina_mut, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_branches")
            .item("item_tango_single"),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .item("item_branches")
            .item("item_tango_single"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    let tree_a = arena_east(100);
    let tree_b = offset(ARENA_WEST, 100, 200);
    s.hero(lina_sil)
        .use_item_on("item_branches", tree_a)
        .until_cast();
    s.hero(lina_mut)
        .use_item_on("item_branches", tree_b)
        .until_cast();
    s.advance(100.ms());

    s.hero(lina_sil)
        .control(lina_sil, ControlKind::Silence, 3.s());
    s.hero(lina_mut).mute(3.s());
    s.advance(100.ms());

    s.hero(lina_sil)
        .use_item_on("item_tango_single", tree_a)
        .until_cast();
    s.advance(100.ms());
    s.observe(lina_sil).has_effect(Ef::TANGO_HEAL).assert_true();

    s.hero(lina_mut)
        .try_use_item_on("item_tango_single", tree_b)
        .expect_any_rejected();
    s.observe(lina_mut)
        .has_effect(Ef::TANGO_HEAL)
        .assert_false();
}

#[test]
fn tango_single_is_unpurchasable_and_unsellable() {
    let (mut s, [arc, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::ARC_WARDEN)
                .level(6)
                .learn(Ab::TEMPEST_DOUBLE, 1),
            Seat::dire(HeroId::EARTHSHAKER),
        ])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(arc).at(fountain).set_gold(1000);
    s.advance(100.ms());

    s.hero(arc)
        .try_order(Order::Buy {
            item: item("item_tango_single"),
        })
        .expect_any_rejected();

    s.hero(arc).item("item_tango_single");
    s.advance(100.ms());
    let slot = s.view(arc).item_slot("item_tango_single");
    s.hero(arc)
        .try_order(Order::Sell { slot })
        .expect_any_rejected();
    assert!(s.view(arc).has_item("item_tango_single"));
}
