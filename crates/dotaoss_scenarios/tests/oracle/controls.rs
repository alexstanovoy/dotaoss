//! Oracle control suite: one minimal scenario per kind of check the live-Dota VScript oracle
//! makes, every expected value taken from Dota 7.42a data. The heroes stand on a band that is
//! clear terrain in Dota (`BASE` east to +1600), so a control that fails on the real client points
//! at the oracle, not at the scenario's geometry.

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind as Dk, HeroId as Hero, ItemId as Item, ItemSlot,
    Order, RejectReason, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, fixed};

const BASE: Vec2 = Vec2::from_ints(8400, 4384);

fn east_of_base(dx: i32) -> Vec2 {
    Vec2::from_ints(8400 + dx, 4384)
}

fn sven_and_pudge(sven: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([sven.at(BASE), Seat::dire(Hero::PUDGE).at(east_of_base(400))])
        .facing_each_other()
        .passive()
        .build()
}

#[test]
fn control_move_order_arrives_at_its_target() {
    let (mut s, [sven, _pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN));
    s.hero(sven)
        .move_to(Vec2::from_ints(8400, 4084))
        .until_arrived_within(3.s());
    s.advance(500.ms());
    s.observe(sven).pos.assert_eq(Vec2::from_ints(8400, 4084));
}

#[test]
fn control_pure_hit_lowers_hp_by_its_amount() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN));
    let mark = s.checkpoint();
    let hp = s.observe(pudge).hp;
    s.deal_damage(sven, pudge, 150, Dk::Pure);
    (hp - s.observe(pudge).hp).assert_eq(150);
    s.observe_damage_since(mark, pudge).assert_eq(150);
}

/// Storm Bolt level 1: `AbilityDamage` 80 magical through Pudge's magic resistance: 25% base plus
/// 0.1% per intelligence point (16 at level 1), 80 * (1 - 0.2616) = 59.07.
#[test]
fn control_storm_bolt_damage_by_source_after_magic_resistance() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 1));
    let mark = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_hit();
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(59);
    s.observe(pudge).stunned.assert_true();
}

/// Storm Bolt level 1: `AbilityManaCost` 110, `AbilityCooldown` 21.
#[test]
fn control_storm_bolt_spends_mana_and_starts_its_cooldown() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 1));
    // Level 1 Sven has 75 base mana plus 16 intelligence at 12 mana each.
    let mana_before = 75 + 16 * 12;
    s.observe(sven).mana.assert_eq(mana_before);
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_cast();
    s.observe(sven).mana.assert_eq(mana_before - 110);
    s.observe(sven)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_eq(21.s());
}

/// Storm Bolt level 1: `bolt_stun_duration` 1 s.
#[test]
fn control_storm_bolt_stun_lasts_its_duration() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 1));
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_hit();
    s.advance(900.ms());
    s.observe(pudge).stunned.assert_true();
    s.advance(200.ms());
    s.observe(pudge).stunned.assert_false();
}

#[test]
fn control_cast_on_cooldown_is_rejected_and_a_ready_cast_is_accepted() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 1));
    s.hero(sven)
        .try_cast_on(Ab::STORM_BOLT, pudge)
        .expect_accepted();
    s.advance(1.s());
    s.hero(sven)
        .try_cast_on(Ab::STORM_BOLT, pudge)
        .expect_any_rejected();
}

/// Blink Dagger: lands on a point inside `blink_range` 1200, `AbilityCooldown` 15.
#[test]
fn control_blink_dagger_lands_on_its_point_and_starts_its_cooldown() {
    let (mut s, [sven, _pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).item(Item::BLINK_DAGGER));
    s.hero(sven)
        .use_item_on(Item::BLINK_DAGGER, east_of_base(900))
        .until_cast();
    s.observe(sven).pos.assert_eq(east_of_base(900));
    s.observe(sven)
        .item(Item::BLINK_DAGGER)
        .cooldown
        .assert_eq(15.s());
}

/// Faerie Fire: `hp_restore` 85, consumed on use.
#[test]
fn control_faerie_fire_heals_its_amount_and_is_consumed() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).item(Item::FAERIE_FIRE));
    s.deal_damage(pudge, sven, 300, Dk::Pure);
    let hp_before = s.observe(sven).hp;
    s.hero(sven).use_item(Item::FAERIE_FIRE).until_cast();
    (hp_before - s.observe(sven).hp).assert_eq(-85);
    s.observe(sven).item(Item::FAERIE_FIRE).has.assert_false();
}

#[test]
fn control_lethal_hit_kills() {
    let (mut s, [sven, pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN));
    s.observe(pudge).alive.assert_true();
    s.deal_damage(sven, pudge, 5000, Dk::Pure);
    s.observe(pudge).alive.assert_false();
}

#[test]
fn control_learned_ability_has_its_level() {
    let (s, [sven, _pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 2));
    s.observe(sven).ability(Ab::STORM_BOLT).level.assert_eq(2);
}

/// Sven at level 1 with no items: armor 3 (base 0 plus 18 agility / 6), move speed 325.
#[test]
fn control_base_armor_and_move_speed_from_hero_data() {
    let (s, [sven, _pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN));
    s.observe(sven).armor.assert_eq(fixed!(3));
    s.observe(sven).move_speed.assert_eq(fixed!(325));
}

/// Iron Branch costs 55. Gold is read outside the `observe` API: the export must mark the scenario
/// partial rather than let it pass on Dota unchecked.
#[test]
fn control_gold_spent_on_a_purchase_is_a_raw_read() {
    let (mut s, [sven, _pudge]) = sven_and_pudge(Seat::rad(Hero::SVEN));
    s.hero(sven).set_gold(1000);
    let before = s.player(sven).gold();
    s.hero(sven).buy(Item::IRON_BRANCH);
    s.advance(100.ms());
    assert_eq!(before - s.player(sven).gold(), 55);
}

/// A hero facing its destination covers its move speed per second from the tick its order lands:
/// the order is sent one tick before the second starts, so 31 ticks of 325 / 30.
#[test]
fn control_move_speed_matches_distance_walked() {
    let (mut s, [sven, _pudge]) = TestServer::arena([
        Seat::rad(Hero::SVEN).at(BASE),
        Seat::dire(Hero::PUDGE).at(east_of_base(1400)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).move_to(east_of_base(900));
    s.advance(1.s());
    s.observe(sven).pos.assert_eq(
        BASE + Vec2 {
            x: dotaoss_proto::Fixed::from_ratio(325, 30).mul_ratio(31, 1),
            y: fixed!(0),
        },
    );
}

/// Storm Bolt `AbilityCastRange` 600 on a target 900 away: the order walks Sven into range, then
/// the bolt lands. Where Sven stops differs (catalog `dotaoss_bug_unit_target_cast_starts_from_too_far_away`).
#[test]
fn control_cast_out_of_range_walks_into_range_first() {
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(Hero::SVEN).at(BASE).learn(Ab::STORM_BOLT, 1),
        Seat::dire(Hero::PUDGE).at(east_of_base(900)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_hit();
    s.observe(pudge).stunned.assert_true();
}

#[test]
fn control_train_uses_the_level_one_skill_point_only_once() {
    let (mut s, [hero]) = TestServer::arena([Seat::rad(Hero::SVEN).passive()]).build();
    let learn = Order::Learn {
        slot: AbilitySlot::of::<0>(),
    };
    s.hero(hero).try_order(learn).expect_accepted();
    s.observe(hero).ability(Ab::STORM_BOLT).level.assert_eq(1);
    s.hero(hero).try_order(learn).expect_any_rejected();
    s.observe(hero).ability(Ab::STORM_BOLT).level.assert_eq(1);
}

/// The client only exposes the outcome. The specific wire reason makes this partial.
#[test]
fn control_specific_rejection_reason_is_a_raw_read() {
    let (mut s, [hero]) =
        TestServer::arena([Seat::rad(Hero::SVEN).learn(Ab::STORM_BOLT, 1).passive()]).build();
    s.hero(hero)
        .try_order(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        })
        .expect_rejected(RejectReason::CannotLearn);
    s.observe(hero).ability(Ab::STORM_BOLT).level.assert_eq(1);
}

#[test]
fn control_swap_then_drop_removes_only_the_swapped_item() {
    let (mut s, [hero]) = TestServer::arena([Seat::rad(Hero::SVEN)
        .at(BASE)
        .items([Item::BOOTS, Item::IRON_BRANCH])
        .passive()])
    .build();
    s.hero(hero)
        .try_order(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<1>(),
        })
        .expect_accepted();
    s.hero(hero)
        .try_order(Order::Put {
            slot: ItemSlot::of::<1>(),
            target: dotaoss_proto::PutTarget::Pos(BASE),
        })
        .expect_accepted();
    s.observe(hero).item(Item::BOOTS).has.assert_false();
    s.observe(hero).item(Item::IRON_BRANCH).has.assert_true();
}

/// A legal sale at the Radiant shop. Without an observed removal the oracle
/// cannot distinguish a rejected order from an unavailable VScript sale.
#[test]
fn control_shop_sale_removes_the_item() {
    let shop = Vec2::from_ints(2100, 2350);
    let (mut s, [hero]) =
        TestServer::arena([Seat::rad(Hero::SVEN).at(shop).item(Item::BOOTS).passive()]).build();
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::of::<0>(),
        })
        .expect_accepted();
    s.observe(hero).item(Item::BOOTS).has.assert_false();
}
