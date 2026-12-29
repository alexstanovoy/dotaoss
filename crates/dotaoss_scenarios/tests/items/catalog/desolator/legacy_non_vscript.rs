//! Shop cost (2x Mithril Hammer 1600 + Blight Stone 300 = 3500g), lock-combine, and 10s
//! disassemble grace tests for `item_desolator`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn desolator_shop_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blight_stone");
    assert_eq!(g0 - s.player(hero).gold(), 300);
    s.hero(hero).set_combine_lock("item_blight_stone", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_mithril_hammer");
    assert_eq!(g1 - s.player(hero).gold(), 1600);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_mithril_hammer");
    assert_eq!(g2 - s.player(hero).gold(), 1600);
    assert!(!s.view(hero).has_item("item_desolator"));

    s.hero(hero).set_combine_lock("item_blight_stone", false);
    s.wait_for_item(hero, "item_desolator", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_desolator")
            .unwrap()
            .sell_price(),
        Some(3500)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_desolator");
    s.wait_for_item_gone(hero, "item_desolator", 1.s());
    assert!(s.view(hero).has_item("item_blight_stone"));
    assert!(s.view(hero).has_item("item_mithril_hammer"));

    s.hero(hero)
        .set_combine_lock("item_blight_stone", false)
        .set_combine_lock("item_mithril_hammer", false);
    // Unlock every component slot (including both Mithril Hammers).
    for slot in 0..6u8 {
        if s.view(hero)
            .item_in(dotaoss_proto::ItemSlot::new(slot).expect("slot"))
            .is_some()
        {
            s.hero(hero).order(Order::SetCombineLock {
                slot: dotaoss_proto::ItemSlot::new(slot).expect("slot"),
                locked: false,
            });
        }
    }
    s.wait_for_item(hero, "item_desolator", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_desolator");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_desolator")
            .unwrap()
            .sell_price(),
        Some(1750)
    );

    // Desolator Corruption also applies -6 armor to enemy buildings (T1 tower).
    let (mut sb, [lion, _foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();
    let dire_t1 = sb.tower(lion, Team::Dire, 1, 1);
    let t_pos = sb.unit_view(dire_t1).pos;
    let t_arm0 = sb.unit_view(dire_t1).armor;
    sb.hero(lion)
        .at(dotaoss_testkit::offset(t_pos, -350, 0))
        .attack(dire_t1)
        .until_hit()
        .hold();
    sb.expect_effect(dire_t1, dotaoss_proto::EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(
        t_arm0 - sb.unit_view(dire_t1).armor,
        dotaoss_proto::Fixed::from_int(6)
    );
}

#[test]
fn desolator_and_blight_stone_corrupt_plague_ward_but_skip_observer_sentry_and_allies() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, ItemId, UnitKind};
    use dotaoss_testkit::{ARENA_WEST, arena_east, offset};

    let (mut s, [deso_hero, blight_hero, veno]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_desolator")
            .item(ItemId::GEM_OF_TRUE_SIGHT),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, 120)
            .item("item_blight_stone")
            .item(ItemId::GEM_OF_TRUE_SIGHT),
        Seat::dire(HeroId::VENOMANCER)
            .level(7)
            .east(350)
            .learn(Ab::PLAGUE_WARD, 4),
    ])
    .passive()
    .build();

    // Summon two enemy Plague Wards plus Observer and Sentry Wards (separate pairs for Desolator
    // and Blight Stone because wards have a 2-hit count; granted separately so they do not
    // auto-combine into a Ward Dispenser).
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, arena_east(140))
        .until_cast();
    let plague_deso = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    s.unit(plague_deso).hold().disarm_self(20.s());
    s.hero(veno).refresh_hero(true, true);
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 140, 120))
        .until_cast();
    let plague_blight = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 1);
    s.unit(plague_blight).hold().disarm_self(20.s());

    // 1. Summoned Plague Wards take Desolator (-6) and Blight Stone (-2) armor corruption.
    let deso_arm0 = s.unit_view(plague_deso).armor;
    s.hero(deso_hero)
        .attack(plague_deso)
        .until_hit_on(plague_deso);
    s.hero(deso_hero).stop();
    assert!(
        s.unit_view(plague_deso)
            .has_effect(Ef::DESOLATOR_CORRUPTION)
    );
    assert_eq!(
        deso_arm0 - s.unit_view(plague_deso).armor,
        Fixed::from_int(6)
    );

    let blight_arm0 = s.unit_view(plague_blight).armor;
    s.hero(blight_hero)
        .attack(plague_blight)
        .until_hit_on(plague_blight);
    s.hero(blight_hero).stop();
    assert!(s.unit_view(plague_blight).has_effect(Ef::CORRUPTION));
    assert_eq!(
        blight_arm0 - s.unit_view(plague_blight).armor,
        Fixed::from_int(2)
    );

    // 2. Observer and Sentry Wards do NOT take Desolator or Blight Stone corruption.
    s.hero(veno)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, offset(ARENA_WEST, 140, -120))
        .until_cast();
    let obs_ward = s.wait_spawn(deso_hero, "Dire Observer Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::Ward
    });
    s.hero(veno)
        .item(ItemId::SENTRY_WARD)
        .use_item_on(ItemId::SENTRY_WARD, offset(ARENA_WEST, 140, -240))
        .until_cast();
    let sentry_ward = s.wait_spawn(deso_hero, "Dire Sentry Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::WardSentry
    });

    for ward in [obs_ward, sentry_ward] {
        s.hero(deso_hero).attack(ward).until_hit_on(ward);
        s.hero(deso_hero).stop();
        assert!(!s.unit_view(ward).has_effect(Ef::DESOLATOR_CORRUPTION));
    }

    s.hero(veno).refresh_hero(true, true);
    s.hero(veno)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, offset(ARENA_WEST, 240, -120))
        .until_cast();
    let obs_ward2 = s.wait_spawn(blight_hero, "Second Dire Observer Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::Ward && u.id != obs_ward.id()
    });
    s.hero(veno)
        .item(ItemId::SENTRY_WARD)
        .use_item_on(ItemId::SENTRY_WARD, offset(ARENA_WEST, 240, -240))
        .until_cast();
    let sentry_ward2 = s.wait_spawn(blight_hero, "Second Dire Sentry Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::WardSentry && u.id != sentry_ward.id()
    });

    for ward in [obs_ward2, sentry_ward2] {
        s.hero(blight_hero).attack(ward).until_hit_on(ward);
        s.hero(blight_hero).stop();
        assert!(!s.unit_view(ward).has_effect(Ef::CORRUPTION));
    }

    // 3. Denied allied creeps do NOT take Desolator or Blight Stone corruption.
    let ally_creep =
        s.spawn_demo_melee_creep(deso_hero, Team::Radiant, offset(ARENA_WEST, -120, 60));
    s.unit(ally_creep).hold().disarm_self(10.s());
    s.set_unit_hp(ally_creep, 250);
    s.advance(100.ms());
    let ally_arm0 = s.unit_view(ally_creep).armor;

    s.hero(deso_hero)
        .attack(ally_creep)
        .until_hit_on(ally_creep);
    s.hero(deso_hero).stop();
    assert!(!s.unit_view(ally_creep).has_effect(Ef::DESOLATOR_CORRUPTION));
    assert_eq!(s.unit_view(ally_creep).armor, ally_arm0);

    s.set_unit_hp(ally_creep, 250);
    s.hero(blight_hero)
        .attack(ally_creep)
        .until_hit_on(ally_creep);
    s.hero(blight_hero).stop();
    assert!(!s.unit_view(ally_creep).has_effect(Ef::CORRUPTION));
    assert_eq!(s.unit_view(ally_creep).armor, ally_arm0);
}
