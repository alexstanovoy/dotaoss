//! Shop cost (1450g, 0g recipe), lock-combine, 10s disassemble grace, direct sale, and Meepo
//! clone Phase Boots active stripping tests for `item_phase_boots` + `item_recipe_phase_boots`.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Order, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn phase_boots_shop_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(5000);

    // Boots (500) + Chainmail (500) + Blades of Attack (450) = 1450 (0g recipe).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_boots");
    assert_eq!(g0 - s.player(hero).gold(), 500);
    s.hero(hero).set_combine_lock("item_boots", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_chainmail");
    assert_eq!(g1 - s.player(hero).gold(), 500);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_blades_of_attack");
    assert_eq!(g2 - s.player(hero).gold(), 450);
    assert!(!s.view(hero).has_item("item_phase_boots"));

    // Unlock -> combines into Phase Boots (sell price 1450 within 10s).
    s.hero(hero).set_combine_lock("item_boots", false);
    s.wait_for_item(hero, "item_phase_boots", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .sell_price(),
        Some(1450)
    );

    // Disassemble within 10s returns Boots + Chainmail + Blades of Attack (no recipe item).
    s.advance(2.s());
    s.hero(hero).disassemble("item_phase_boots");
    s.wait_for_item_gone(hero, "item_phase_boots", 1.s());
    assert!(s.view(hero).has_item("item_boots"));
    assert!(s.view(hero).has_item("item_chainmail"));
    assert!(s.view(hero).has_item("item_blades_of_attack"));

    // Re-combine, wait >10s -> disassemble rejected, sell price = 725 (50% of 1450).
    s.hero(hero)
        .set_combine_lock("item_boots", false)
        .set_combine_lock("item_chainmail", false)
        .set_combine_lock("item_blades_of_attack", false);
    s.wait_for_item(hero, "item_phase_boots", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_phase_boots");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .sell_price(),
        Some(725)
    );
}

#[test]
fn phase_boots_active_buff_ends_immediately_when_sold_by_hero() {
    let (mut s, [es, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(es)
        .at(home)
        .hold()
        .set_gold(5000)
        .buy("item_boots")
        .buy("item_chainmail")
        .buy("item_blades_of_attack");
    s.wait_for_item(es, "item_phase_boots", 1.s());

    // Control: activating Phase Boots grants PHASE_BOOTS_ACTIVE, Phased, and +20% MS (370 -> 444).
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(es).phased.assert_true();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(444));

    // Direct sale at shop immediately strips Phase Boots active buff and restores base MS (315).
    s.hero(es).sell("item_phase_boots");
    s.observe(es).item("item_phase_boots").has.assert_false();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(es).phased.assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));
}

#[test]
fn phase_boots_active_buff_ends_immediately_when_sold_by_spirit_bear() {
    let (mut s, [druid, _foe]) = TestServer::fountain_duel(HeroId::LONE_DRUID, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(druid).at(home).hold().set_gold(5000);
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear spawns", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepHero
    });
    s.unit(bear).at(home + Vec2::from_ints(80, 0)).hold();
    let base_bear_ms = s.unit_view(bear).move_speed;

    s.hero(druid)
        .buy("item_boots")
        .buy("item_chainmail")
        .buy("item_blades_of_attack");
    s.wait_for_item(druid, "item_phase_boots", 1.s());
    s.hero(druid).put_item("item_phase_boots", bear);
    assert!(s.unit_view(bear).has_item("item_phase_boots"));

    // Control: activating Phase Boots on Spirit Bear grants PHASE_BOOTS_ACTIVE and Phased.
    s.unit(bear).use_item("item_phase_boots").until_cast();
    s.observe(bear)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(bear).phased.assert_true();
    assert!(s.unit_view(bear).move_speed > base_bear_ms);

    // Direct sale by Spirit Bear at shop immediately strips Phase Boots active buff.
    s.unit(bear).sell("item_phase_boots");
    assert!(!s.unit_view(bear).has_item("item_phase_boots"));
    s.observe(bear)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(bear).phased.assert_false();
    s.observe(bear).move_speed.assert_eq(base_bear_ms);
}

#[test]
fn phase_boots_active_buff_ends_on_meepo_clone_when_main_hero_stows_or_drops_boots() {
    let (mut s, [meepo, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(6)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_phase_boots"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    let active_ms = s.unit_view(clone).move_speed;

    // 1. Backpack on main Meepo strips Phase Boots active from the clone once mirrored out.
    s.unit(clone).use_item("item_phase_boots").until_cast();
    s.observe(clone)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(clone).phased.assert_true();
    assert!(s.unit_view(clone).move_speed > active_ms);

    s.hero(meepo).backpack("item_phase_boots", 0);
    s.advance(150.ms());
    let base_ms = s.unit_view(clone).move_speed;
    assert!(
        !(0..6).any(|slot| {
            s.unit_view(clone)
                .item_in(ItemSlot::new(slot).expect("active slot"))
                .is_some_and(|it| it.id == ItemId::PHASE_BOOTS)
        }),
        "clone should not keep Phase Boots in active slots after main Meepo backpacks it"
    );
    s.observe(clone)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(clone).phased.assert_false();
    assert!(base_ms < active_ms);

    // 2. Drop on main Meepo also strips Phase Boots active from the clone once mirrored out.
    s.hero(meepo)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(8.5.s());
    assert!(s.unit_view(clone).has_item("item_phase_boots"));
    s.unit(clone).use_item("item_phase_boots").until_cast();
    s.observe(clone)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(clone).phased.assert_true();

    s.hero(meepo).drop_item("item_phase_boots", arena_east(60));
    s.advance(250.ms());
    assert!(!s.unit_view(clone).has_item("item_phase_boots"));
    s.observe(clone)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(clone).phased.assert_false();
    s.observe(clone).move_speed.assert_eq(base_ms);
}
