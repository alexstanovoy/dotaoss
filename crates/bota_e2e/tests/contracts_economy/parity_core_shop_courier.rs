//! Protocol-only E2E migration of `parity_742a_core.rs` Domain 1 (Shop, Inventory, Stash,
//! Backpack, Drop, Disassembly, Neutral Crafting: SHOP-01..22) and Domain 2 (Couriers:
//! COUR-01..19).

use bota_core::{CampKind, DOTA_HOME_SHOPS, DOTA_ID, item_by_key, map_of};
use bota_proto::{
    AbilityId, ActivityFlags, Angle, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
    SlotId, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, item, ms, secs};

fn find_item_slot(srv: &TestServer, seat: SeatHandle, id: ItemId) -> Option<ItemSlot> {
    srv.view(seat)
        .items
        .iter()
        .position(|s| s.is_some_and(|it| it.id == id))
        .map(|i| ItemSlot(u8::try_from(i).unwrap()))
}

fn stock_left(srv: &TestServer, seat: SeatHandle, team: Team, id: ItemId) -> u8 {
    srv.view_of(seat)
        .as_view()
        .stock
        .iter()
        .find(|s| s.team == team && s.item == id)
        .map_or(0, |s| s.left)
}

#[test]
fn shop_trigger_polygon_stock_refund_auto_combine_pregame_grace_and_mark_for_sell() {
    // SHOP-01: Home-shop access uses trigger_shop polygon (`DOTA_HOME_SHOPS`), not 1000u circle.
    let front_in_trigger = Vec2::from_ints(3000, 2800);
    assert!(DOTA_HOME_SHOPS.iter().any(|z| z.contains(front_in_trigger)));
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(front_in_trigger)
                .gold(5000),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv.hero(axe).buy(ItemId::IRON_BRANCH);
    assert!(
        srv.view(axe).slot_of(ItemId::IRON_BRANCH).is_some(),
        "SHOP-01: purchase inside trigger_shop polygon goes directly into bag"
    );

    // SHOP-02: Selling a limited-stock item returns stock to team shop stock.
    let obs = ItemId::OBSERVER_WARD;
    let before = stock_left(&srv, axe, Team::Radiant, obs);
    assert_eq!(before, 2);
    srv.hero(axe).buy(obs);
    assert_eq!(stock_left(&srv, axe, Team::Radiant, obs), before - 1);
    let obs_slot = srv.view(axe).slot_of(obs).unwrap();
    srv.hero(axe).order(Order::Sell { slot: obs_slot });
    assert_eq!(stock_left(&srv, axe, Team::Radiant, obs), before);

    // SHOP-11: Item bought during pregame keeps 100% full refund past 10s (up to 30s grace).
    let gold_before = srv.player(axe).gold.unwrap();
    srv.hero(axe).buy(ItemId::BOOTS);
    assert_eq!(gold_before - srv.player(axe).gold.unwrap(), 500);
    let boots_slot = srv.view(axe).slot_of(ItemId::BOOTS).unwrap();
    srv.advance(secs(12.0));
    let before_sell = srv.player(axe).gold.unwrap();
    srv.hero(axe).order(Order::Sell { slot: boots_slot });
    assert_eq!(srv.player(axe).gold.unwrap() - before_sell, 500);

    // SHOP-03: Buying completing Bracer recipe with all 15/15 slots full auto-combines.
    let (mut srv3, [axe3, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .gold(5000)
                .item(item("item_gauntlets"))
                .item(ItemId::CIRCLET),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    for _ in 0..13 {
        srv3.hero(axe3).item(ItemId::IRON_BRANCH);
    }
    assert!(srv3.view(axe3).items.iter().all(Option::is_some));
    assert!(
        srv3.player(axe3)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_some)
    );
    srv3.hero(axe3).buy(item("item_recipe_bracer"));
    assert!(srv3.view(axe3).slot_of(ItemId::BRACER).is_some());

    // SHOP-09: Dead-bought TP scroll (mixed free + paid stack) is sellable while dead.
    let (mut srv9, [axe9, sven9]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(2000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv9.hero(sven9).destroy(axe9);
    srv9.wait_for_death(axe9, secs(1.0));
    assert!(srv9.player(axe9).respawn_left > 0);
    srv9.hero(axe9).buy(ItemId::TOWN_PORTAL_SCROLL);
    srv9.hero(axe9)
        .try_order(Order::Sell {
            slot: ItemSlot::TOWN_PORTAL,
        })
        .expect_accepted();

    // SHOP-12: Mark for Sell survives hero death and auto-sells on respawn in fountain.
    let (mut srv12, [axe12, sven12]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let br_slot = srv12.view(axe12).slot_of(ItemId::IRON_BRANCH).unwrap();
    srv12.hero(axe12).order(Order::Sell { slot: br_slot });
    assert_eq!(
        srv12.view(axe12).items[usize::from(br_slot.0)].and_then(|i| i.selling),
        Some(true)
    );
    srv12.hero(sven12).destroy(axe12);
    srv12.wait_for_death(axe12, secs(1.0));
    srv12.hero(axe12).respawn();
    srv12.advance(ms(150));
    assert!(srv12.view(axe12).slot_of(ItemId::IRON_BRANCH).is_none());

    // SHOP-14: Limited item initial stock timer (Infused Raindrop at 3:00) follows SetGameTime.
    srv.start_game();
    srv.set_game_time(190);
    srv.advance(ms(100));
    assert!(stock_left(&srv, axe, Team::Radiant, item("item_infused_raindrop")) >= 1);

    // SHOP-22: Removed recipe `item_recipe_revenants_brooch` is absent from 7.42a catalogue.
    assert!(item_by_key("item_recipe_revenants_brooch").is_none());
    let _ = sven;
}

#[test]
fn shop_madstone_drop_midas_double_bundle_and_pregame_neutral_offers() {
    // SHOP-13: Neutral crafting offers pre-generated at match start (during pregame).
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    assert_eq!(
        srv.session(axe)
            .my_neutral_crafting()
            .and_then(|nc| nc.offer_tier),
        Some(1),
        "SHOP-13: neutral crafting offers must be pre-generated in pregame"
    );

    // SHOP-04: Clearing neutral camp with enemy within 800u drops physical Madstone bundle.
    srv.start_game();
    srv.set_game_time(65);
    srv.spawn_neutrals();
    let camp0 = map_of(DOTA_ID).camps[0].pos;
    srv.hero(axe).at(camp0 + Vec2::from_ints(300, 0));
    srv.hero(sven).at(camp0 + Vec2::from_ints(-350, 0));
    srv.advance(ms(100));
    let camp0_creeps = srv.find_units(axe, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp0, Fixed::from_int(600))
    });
    assert!(!camp0_creeps.is_empty());
    let mad_before = srv.session(axe).my_madstone().unwrap_or(0);
    for c in camp0_creeps {
        srv.hero(axe).destroy(c);
    }
    srv.advance(ms(100));
    assert!(!srv.view_of(axe).as_view().loot.is_empty());
    assert_eq!(srv.session(axe).my_madstone().unwrap_or(0), mad_before);

    // SHOP-05: Midas Transmute on last creep of neutral camp awards BOTH Transmute + camp-clear Madstone (>=4).
    let (mut srv5, [axe5, sven5]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_hand_of_midas")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv5.start_game();
    srv5.set_game_time(65);
    srv5.spawn_neutrals();
    let small_pos = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap()
        .pos;
    srv5.hero(axe5)
        .at(small_pos + Vec2::from_ints(450, 0))
        .refresh();
    srv5.hero(sven5).at(Vec2::from_ints(15_528, 15_304));
    srv5.advance(ms(100));
    let creeps5 = srv5.find_units(axe5, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(small_pos, Fixed::from_int(600))
    });
    assert!(creeps5.len() >= 2);
    for &c in &creeps5[..creeps5.len() - 1] {
        srv5.hero(axe5).destroy(c);
    }
    let mad5_before = srv5.session(axe5).my_madstone().unwrap_or(0);
    let last = *creeps5.last().unwrap();
    srv5.hero(axe5)
        .use_item_on(item("item_hand_of_midas"), last);
    srv5.wait_until(secs(2.0), "Midas awards both Madstone bundles", |s| {
        s.session(axe5).my_madstone().unwrap_or(0) >= mad5_before + 4
    });
}

#[test]
fn shop_cooldown_rates_shareability_disassemble_raindrop_lock_hex_drop_ally_loot_and_cheese_nw() {
    // SHOP-06 (part 1): Blink in courier main slot 0 ticks cooldown at 1.0x (60t over 2s).
    let (mut srv, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let cour = srv.courier_unit(axe);
    let blink_to = srv.view(axe).pos + Vec2::from_ints(300, 0);
    srv.hero(axe).use_item_on(ItemId::BLINK_DAGGER, blink_to);
    srv.wait_until(secs(1.0), "Blink on cooldown", |s| {
        s.view(axe)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BLINK_DAGGER && i.cooldown_left > 400)
    });
    let axe_pos = srv.view(axe).pos;
    srv.unit(cour).move_to(axe_pos);
    srv.wait_until(secs(3.0), "courier reaches Axe", |s| {
        s.unit_view(cour).pos.within(axe_pos, Fixed::from_int(140))
    });
    let blink_slot = srv.view(axe).slot_of(ItemId::BLINK_DAGGER).unwrap();
    let cour_id = srv.unit_view(cour).id;
    srv.hero(axe).order(Order::Put {
        slot: blink_slot,
        target: Target::Unit(cour_id),
    });
    srv.wait_until(secs(1.0), "Blink placed on courier", |s| {
        s.unit_view(cour).items[0].is_some_and(|i| i.id == ItemId::BLINK_DAGGER)
    });
    let cd_start = srv.unit_view(cour).items[0].unwrap().cooldown_left;
    srv.advance(secs(2.0));
    let cd_end = srv.unit_view(cour).items[0].unwrap().cooldown_left;
    assert_eq!(cd_start - cd_end, 60, "courier main slot ticks at 1.0x");

    // SHOP-06 (part 2): Hand of Midas charge restore ticks at 0.5x in stash (not frozen 0.0x, not 1.0x).
    let (mut srv_m, [axe_m, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_hand_of_midas")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv_m.start_game();
    srv_m.set_game_time(65);
    srv_m.spawn_neutrals();
    let camp_pos = map_of(DOTA_ID).camps[0].pos;
    let home = srv_m.view(axe_m).pos;
    srv_m.hero(axe_m).at(camp_pos + Vec2::from_ints(200, 0));
    srv_m.advance(ms(100));
    let creep = srv_m
        .find_unit(axe_m, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(600))
        })
        .unwrap();
    srv_m
        .hero(axe_m)
        .use_item_on(item("item_hand_of_midas"), creep);
    srv_m.wait_until(secs(1.0), "Midas consumes a charge", |s| {
        s.view(axe_m)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == item("item_hand_of_midas") && i.charges == Some(1))
    });
    srv_m.hero(axe_m).at(home);
    let midas_slot = srv_m
        .view(axe_m)
        .slot_of(item("item_hand_of_midas"))
        .unwrap();
    srv_m.hero(axe_m).order(Order::Swap {
        from: midas_slot,
        to: ItemSlot(9),
    });
    assert_eq!(
        srv_m.player(axe_m).stash.as_ref().unwrap()[0]
            .unwrap()
            .charges,
        Some(1)
    );
    // Midas restore time is 110s at 1.0x -> 220s at 0.5x in stash.
    srv_m.advance(secs(130.0));
    assert_eq!(
        srv_m.player(axe_m).stash.as_ref().unwrap()[0]
            .unwrap()
            .charges,
        Some(1),
        "must not recharge at 1.0x in stash"
    );
    srv_m.advance(secs(100.0));
    assert_eq!(
        srv_m.player(axe_m).stash.as_ref().unwrap()[0]
            .unwrap()
            .charges,
        Some(2),
        "must recharge at 0.5x in stash rather than freezing"
    );

    // SHOP-07 & SHOP-18: Shareability (Greater Horn usable by ally, Clarity not) & ally cannot attack dropped item.
    let (mut srv7, [axe7, sven7, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_horn_of_battle_greater"))
                .item(item("item_clarity"))
                .item(ItemId::BOOTS),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(90, 0)),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let sven7_id = srv7.entity_of(axe7, sven7).unwrap();
    let horn_s = srv7
        .view(axe7)
        .slot_of(item("item_horn_of_battle_greater"))
        .unwrap();
    srv7.hero(axe7).order(Order::Put {
        slot: horn_s,
        target: Target::Unit(sven7_id),
    });
    srv7.wait_until(secs(1.0), "Sven receives Greater Horn", |s| {
        find_item_slot(s, sven7, item("item_horn_of_battle_greater")).is_some()
    });
    let sven_horn = srv7
        .view(sven7)
        .slot_of(item("item_horn_of_battle_greater"))
        .unwrap();
    srv7.hero(sven7)
        .try_order(Order::Use {
            slot: sven_horn,
            target: Target::None,
        })
        .expect_accepted();
    let clar_s = srv7.view(axe7).slot_of(item("item_clarity")).unwrap();
    srv7.hero(axe7).order(Order::Put {
        slot: clar_s,
        target: Target::Unit(sven7_id),
    });
    srv7.wait_until(secs(1.0), "Sven receives Clarity", |s| {
        find_item_slot(s, sven7, item("item_clarity")).is_some()
    });
    let sven_clar = srv7.view(sven7).slot_of(item("item_clarity")).unwrap();
    let sven_self = srv7.view(sven7).id;
    srv7.hero(sven7)
        .try_order(Order::Use {
            slot: sven_clar,
            target: Target::Unit(sven_self),
        })
        .expect_any_rejected();
    let boots_s = srv7.view(axe7).slot_of(ItemId::BOOTS).unwrap();
    srv7.hero(axe7).order(Order::Put {
        slot: boots_s,
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(40, 0)),
    });
    srv7.wait_until(secs(1.0), "Boots on ground", |s| {
        !s.view_of(sven7).as_view().loot.is_empty()
    });
    let loot_id = srv7.view_of(sven7).as_view().loot[0].id;
    srv7.hero(sven7)
        .try_order(Order::Attack {
            target: Target::Unit(loot_id),
        })
        .expect_any_rejected();
    assert!(!srv7.view_of(axe7).as_view().loot.is_empty());

    // SHOP-08: Disassembling backpack-muted Vanguard produces 0-mute components.
    let (mut srv8, [axe8, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_vanguard")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let vg = srv8.view(axe8).slot_of(item("item_vanguard")).unwrap();
    srv8.hero(axe8).order(Order::Swap {
        from: vg,
        to: ItemSlot(6),
    });
    srv8.advance(secs(6.0));
    srv8.hero(axe8).order(Order::Swap {
        from: ItemSlot(6),
        to: vg,
    });
    assert!(srv8.view(axe8).items[usize::from(vg.0)].unwrap().mute_left > 100);
    srv8.hero(axe8).order(Order::Disassemble { slot: vg });
    assert_eq!(
        srv8.view(axe8)
            .items
            .iter()
            .flatten()
            .map(|i| i.mute_left)
            .max()
            .unwrap_or(0),
        0
    );

    // SHOP-10: Partially used Infused Raindrop (1/6 charges) sells for proportional 18g.
    let (mut srv10, [axe10, lina10]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000)
                .item(item("item_infused_raindrop")),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::DRAGON_SLAVE, 4),
        ])
        .build();
    let home10 = map_of(DOTA_ID).fountains[0] + Vec2::from_ints(500, 500);
    // Consume 5 of 6 charges via real magical spell damage >=75 spaced past Raindrop's 7s CD.
    for _ in 0..5 {
        srv10.hero(lina10).refresh();
        srv10.hero(lina10).cast_on(AbilityId::DRAGON_SLAVE, axe10);
        srv10.advance(secs(8.0));
    }
    let rd_slot = srv10
        .view(axe10)
        .slot_of(item("item_infused_raindrop"))
        .unwrap();
    assert_eq!(
        srv10.view(axe10).items[usize::from(rd_slot.0)]
            .unwrap()
            .charges,
        Some(1)
    );
    srv10.hero(axe10).at(home10);
    let g_before = srv10.player(axe10).gold.unwrap();
    srv10.hero(axe10).order(Order::Sell { slot: rd_slot });
    assert_eq!(srv10.player(axe10).gold.unwrap() - g_before, 18);

    // SHOP-15: Combine-locked Observer Ward does not auto-merge into Ward Dispenser.
    let (mut srv15, [axe15, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .gold(500)
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let o_slot = srv15.view(axe15).slot_of(ItemId::OBSERVER_WARD).unwrap();
    srv15
        .hero(axe15)
        .try_order(Order::SetCombineLock {
            slot: o_slot,
            locked: true,
        })
        .expect_accepted();
    srv15.hero(axe15).buy(ItemId::SENTRY_WARD);
    assert!(
        srv15
            .view(axe15)
            .slot_of(item("item_ward_dispenser"))
            .is_none()
    );

    // SHOP-16 & SHOP-21: Hexed hero cannot drop item; dropped Cheese contributes 0 to owner NW.
    let (mut srv16, [axe16, lion16]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::IRON_BRANCH)
                .item(item("item_cheese")),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(7)
                .learn(AbilityId::HEX, 4),
        ])
        .build();
    let nw_carrying = srv16.player(axe16).current_net_worth.unwrap();
    let ch_slot = srv16.view(axe16).slot_of(item("item_cheese")).unwrap();
    srv16.hero(axe16).order(Order::Put {
        slot: ch_slot,
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(40, 0)),
    });
    srv16.wait_until(secs(1.0), "Cheese dropped", |s| {
        !s.view_of(axe16).as_view().loot.is_empty()
    });
    assert!(srv16.player(axe16).current_net_worth.unwrap() <= nw_carrying - 500);

    srv16.hero(lion16).cast_on(AbilityId::HEX, axe16);
    srv16.wait_for_effect(axe16, EffectId::LION_VOODOO, secs(1.0));
    let br_s = srv16.view(axe16).slot_of(ItemId::IRON_BRANCH).unwrap();
    let _ = srv16.hero(axe16).try_order(Order::Put {
        slot: br_s,
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(-40, 0)),
    });
    srv16.advance(ms(200));
    assert!(srv16.view(axe16).slot_of(ItemId::IRON_BRANCH).is_some());
}

#[test]
fn courier_slots_fountain_floor_regen_immunity_abilities_angles_ancient_burst_and_overflow() {
    // COUR-01, COUR-02, COUR-07, COUR-14, COUR-17: 9 cargo slots, lvl-30 fountain floor >=580 & burst >=800,
    // distinct 7.42a abilities, ancient+non-AoE flags, authored spawn angles.
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let rad_c = srv.courier_unit(axe);
    let dire_c = srv.courier_unit(sven);
    assert_eq!(srv.unit_view(rad_c).items.len(), 9);
    assert!(
        srv.unit_view(rad_c).facing != Angle::default()
            || srv.unit_view(dire_c).facing != Angle::default(),
        "COUR-17: authored spawn angles"
    );
    let keys: Vec<&str> = srv
        .unit_view(rad_c)
        .abilities
        .iter()
        .filter_map(|a| bota_core::ability_def(a.id).map(|d| d.key))
        .collect();
    assert!(keys.len() >= 7);
    assert!(keys.contains(&"courier_go_to_secretshop"));
    assert!(keys.contains(&"courier_autodeliver"));
    const { assert!(bota_core::COURIER.ancient) };
    assert!(!bota_core::kind_def(UnitKind::Courier).struck_by_area_spells);

    srv.hero(axe).level(30);
    assert!(srv.unit_view(rad_c).move_speed.to_int() >= 580);
    srv.unit(rad_c).cast(AbilityId::BURST);
    assert!(srv.unit_view(rad_c).move_speed.to_int() >= 800);

    // COUR-15: Speed Burst castable while hasted (Dark Seer Surge).
    let (mut srv15, [ds, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .level(12)
                .learn(AbilityId::SURGE, 4)
                .refresh(),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let ds_c = srv15.courier_unit(ds);
    srv15.hero(ds).cast_on(AbilityId::SURGE, ds_c);
    srv15.wait_until(secs(1.0), "courier hasted by Surge", |s| {
        s.unit_view(ds_c).activity.modifiers.bits & ActivityFlags::HASTE != 0
    });
    srv15.unit(ds_c).cast(AbilityId::BURST);
    let burst_cd = srv15
        .unit_view(ds_c)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::BURST)
        .unwrap()
        .cooldown_left;
    assert!(
        burst_cd > 3500,
        "COUR-15: Burst activated while hasted (cd={burst_cd})"
    );

    // COUR-03: Outside fountain, courier has 0 HP regen even next to allied Flagbearer Creep.
    let (mut srv3, [axe3, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(15),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv3.start_game();
    srv3.set_game_time(119);
    srv3.wait_until(secs(3.0), "Radiant Flagbearer spawns", |s| {
        s.find_unit(axe3, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .is_some()
    });
    let fb = srv3
        .find_unit(axe3, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .unwrap();
    let c3 = srv3.courier_unit(axe3);
    let fb_id = srv3.unit_view(fb).id;
    srv3.unit(c3).order(Order::Move {
        target: Target::Unit(fb_id),
    });
    srv3.unit(c3).cast(AbilityId::BURST);
    srv3.wait_until(
        secs(25.0),
        "courier reaches Flagbearer outside fountain",
        |s| {
            let fb_p = s.unit_view(fb).pos;
            s.unit_view(c3).pos.within(fb_p, Fixed::from_int(300))
                && !s.unit_view(c3).has_effect(EffectId::FOUNTAIN)
        },
    );
    srv3.advance(ms(500));
    assert_eq!(srv3.unit_view(c3).hp_regen, Fixed::ZERO);

    // COUR-16 & COUR-18: Full stash overflows home-shop purchase to courier; undropped Rapier transfers to courier.
    let (mut srv16, [axe16, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..6 {
        srv16.hero(axe16).buy(ItemId::IRON_BRANCH);
    }
    assert!(
        srv16
            .player(axe16)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_some)
    );
    let c16 = srv16.courier_unit(axe16);
    srv16
        .hero(axe16)
        .try_order(Order::Buy {
            item: ItemId::BOOTS,
        })
        .expect_accepted();
    assert!(
        srv16
            .unit_view(c16)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS)
    );
    let (mut srv18, [axe18, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_rapier")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let c18 = srv18.courier_unit(axe18);
    let rap = srv18.view(axe18).slot_of(item("item_rapier")).unwrap();
    let c18_id = srv18.unit_view(c18).id;
    srv18
        .hero(axe18)
        .try_order(Order::Put {
            slot: rap,
            target: Target::Unit(c18_id),
        })
        .expect_accepted();
}

#[test]
fn courier_delivery_auto_combine_skip_locked_aegis_full_bag_enemy_fountain_and_kills() {
    // COUR-04: Courier delivering Bracer recipe to 9/9 full hero auto-combines Bracer.
    let (mut srv4, [axe4, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000)
                .item(item("item_gauntlets"))
                .item(ItemId::CIRCLET),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..7 {
        srv4.hero(axe4).item(ItemId::IRON_BRANCH);
    }
    assert!(srv4.view(axe4).items.iter().all(Option::is_some));
    srv4.hero(axe4).buy(item("item_recipe_bracer"));
    let c4 = srv4.courier_unit(axe4);
    srv4.unit(c4).cast(AbilityId::TAKE_STASH);
    srv4.wait_until(secs(35.0), "courier delivers & auto-combines Bracer", |s| {
        find_item_slot(s, axe4, ItemId::BRACER).is_some()
    });

    // COUR-06: Courier delivery skips combine-locked items and teammate items.
    let (mut srv6, [axe6, sven6, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::BOOTS),
            SeatSpec::radiant(HeroId::SVEN).item(ItemId::CIRCLET),
            SeatSpec::dire(HeroId::LINA),
        ])
        .build();
    let c6 = srv6.courier_unit(axe6);
    let c6_id_axe = srv6.unit_view(c6).id;
    let c6_id_sven = srv6
        .view_of(sven6)
        .units()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(SlotId(0)))
        .unwrap()
        .id;
    let b6 = srv6.view(axe6).slot_of(ItemId::BOOTS).unwrap();
    srv6.hero(axe6).order(Order::Put {
        slot: b6,
        target: Target::Unit(c6_id_axe),
    });
    let ci6 = srv6.view(sven6).slot_of(ItemId::CIRCLET).unwrap();
    srv6.hero(sven6).order(Order::Put {
        slot: ci6,
        target: Target::Unit(c6_id_sven),
    });
    srv6.wait_until(secs(3.0), "courier holds both items", |s| {
        s.unit_view(c6).items.iter().flatten().count() == 2
    });
    let c_boots = srv6
        .unit_view(c6)
        .items
        .iter()
        .position(|s| s.is_some_and(|i| i.id == ItemId::BOOTS))
        .map(|i| ItemSlot(u8::try_from(i).unwrap()))
        .unwrap();
    srv6.unit(c6).order(Order::SetCombineLock {
        slot: c_boots,
        locked: true,
    });
    srv6.unit(c6).cast(AbilityId::DELIVER);
    srv6.advance(secs(1.0));
    assert!(srv6.view(axe6).slot_of(ItemId::BOOTS).is_none());
    assert!(srv6.view(axe6).slot_of(ItemId::CIRCLET).is_none());

    // COUR-10 & COUR-11: Courier keeps delivering while owner reincarnates with Aegis,
    // and keeps undelivered cargo aboard when living hero has 9/9 full bag.
    let (mut srv10, [axe10, sven10]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000)
                .item(item("item_aegis")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv10.hero(axe10).buy(ItemId::BOOTS);
    let c10 = srv10.courier_unit(axe10);
    srv10.unit(c10).cast(AbilityId::TAKE_STASH);
    srv10.wait_until(secs(30.0), "courier approaches Axe with Boots", |s| {
        s.unit_view(c10)
            .pos
            .within(ARENA_WEST, Fixed::from_int(800))
    });
    let dist_before = srv10.unit_view(c10).pos.distance_squared(ARENA_WEST);
    srv10.hero(sven10).destroy(axe10);
    srv10.advance(secs(1.5));
    let dist_during = srv10.unit_view(c10).pos.distance_squared(ARENA_WEST);
    assert!(
        dist_during < dist_before,
        "COUR-10: courier keeps heading to Aegis-reincarnating owner instead of returning home"
    );
    srv10.wait_until(
        secs(10.0),
        "Boots delivered after Aegis reincarnation",
        |s| s.is_alive(axe10) && find_item_slot(s, axe10, ItemId::BOOTS).is_some(),
    );

    let (mut srv11, [axe11, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..9 {
        srv11.hero(axe11).item(ItemId::IRON_BRANCH);
    }
    srv11.hero(axe11).buy(ItemId::BOOTS);
    let c11 = srv11.courier_unit(axe11);
    srv11.unit(c11).cast(AbilityId::TAKE_STASH);
    srv11.wait_until(secs(30.0), "courier reaches full-bag Axe", |s| {
        s.unit_view(c11)
            .pos
            .within(ARENA_WEST, Fixed::from_int(420))
    });
    let rad_f = map_of(DOTA_ID).fountains[0];
    srv11.wait_until(
        secs(30.0),
        "courier returns home after failed delivery",
        |s| s.unit_view(c11).pos.within(rad_f, Fixed::from_int(1100)),
    );
    srv11.advance(secs(1.0));
    assert!(
        srv11
            .unit_view(c11)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS),
        "COUR-11: courier keeps undelivered Boots aboard when living hero bag is full"
    );
    assert!(
        srv11
            .player(axe11)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_none),
        "COUR-11: courier must not PutBack Boots into stash"
    );

    // COUR-12: Courier stash access policy in enemy fountain is consistent between TAKE_STASH and Swap.
    let (mut srv12, [axe12, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(20)
                .gold(2000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv12.hero(axe12).buy(ItemId::BOOTS);
    let c12 = srv12.courier_unit(axe12);
    let dire_f = map_of(DOTA_ID).fountains[1] - Vec2::from_ints(500, 500);
    srv12.unit(c12).cast(AbilityId::SHIELD);
    srv12.unit(c12).at(dire_f);
    srv12.unit(c12).cast(AbilityId::TAKE_STASH);
    srv12.advance(ms(150));
    let grabbed = srv12
        .unit_view(c12)
        .items
        .iter()
        .flatten()
        .any(|i| i.id == ItemId::BOOTS);
    let swap_ok = srv12
        .unit(c12)
        .try_order(Order::Swap {
            from: ItemSlot(9),
            to: ItemSlot(0),
        })
        .is_accepted();
    assert_eq!(
        grabbed, swap_ok,
        "COUR-12: consistent stash access in enemy fountain"
    );

    // COUR-09: Marci lvl-1 Special Delivery raises courier to lvl 4 -> respawn = 65s (1950t).
    let (mut srv9, [marci, sven9]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let m_c = srv9.courier_unit(marci);
    assert_eq!(srv9.unit_view(m_c).level, 4);
    let m_c_foe = srv9
        .find_unit(sven9, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Radiant
        })
        .unwrap();
    srv9.hero(sven9).destroy(m_c_foe);
    let rl = srv9.player(marci).courier_respawn_left.unwrap();
    assert!(
        (1900..=1950).contains(&rl),
        "COUR-09: expected ~1950t (65s), got {rl}"
    );

    // COUR-05, COUR-13, COUR-19: Spirit Bear 1-shots Fragile courier; SF courier kill adds 0 CS/souls;
    // Riki courier kill announces killer and grants Cloak & Dagger XP.
    let (mut srv5, [ld, sven5]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv5.hero(ld).cast(AbilityId::SPIRIT_BEAR);
    srv5.wait_until(secs(2.0), "Spirit Bear spawns", |s| {
        s.find_unit(ld, |u| u.kind == UnitKind::CreepHero).is_some()
    });
    let bear = srv5
        .find_unit(ld, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    let d_c5 = srv5.courier_unit(sven5);
    let bear_pos = srv5.unit_view(bear).pos;
    srv5.unit(d_c5).at(bear_pos + Vec2::from_ints(90, 0));
    srv5.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c5).has_effect(EffectId::FOUNTAIN)
    });
    let d_c5_rad = srv5
        .find_unit(ld, |u| u.kind == UnitKind::Courier && u.team == Team::Dire)
        .unwrap();
    srv5.unit(bear).attack(d_c5_rad);
    srv5.wait_until(
        secs(1.1),
        "Spirit Bear kills Fragile courier in 1 hit",
        |s| s.courier(sven5).is_none(),
    );

    let (mut srv13, [sf, sven13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .item(item("item_moon_shard")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
        ])
        .build();
    let d_c13 = srv13.courier_unit(sven13);
    srv13.unit(d_c13).at(ARENA_WEST + Vec2::from_ints(150, 0));
    srv13.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c13).has_effect(EffectId::FOUNTAIN)
    });
    let lh_before = srv13.player(sf).creep_score.map_or(0, |cs| cs.last_hits);
    let souls = |s: &TestServer| {
        s.view(sf)
            .effects
            .iter()
            .find(|e| e.id == EffectId::SOULS)
            .and_then(|e| e.stacks)
            .unwrap_or(0)
    };
    let souls_before = souls(&srv13);
    let d_c13_rad = srv13
        .find_unit(sf, |u| u.kind == UnitKind::Courier && u.team == Team::Dire)
        .unwrap();
    srv13.hero(sf).attack(d_c13_rad);
    srv13.wait_until(secs(4.0), "SF kills enemy courier", |s| {
        s.courier(sven13).is_none()
    });
    assert_eq!(
        srv13.player(sf).creep_score.map_or(0, |cs| cs.last_hits),
        lh_before
    );
    assert_eq!(souls(&srv13), souls_before);

    let (mut srv19, [riki, sven19]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
        ])
        .build();
    let d_c19 = srv19.courier_unit(sven19);
    srv19.unit(d_c19).at(ARENA_WEST + Vec2::from_ints(120, 0));
    srv19.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c19).has_effect(EffectId::FOUNTAIN)
    });
    srv19.clear_events();
    let xp_before = srv19.player(riki).xp;
    let riki_id = srv19.view(riki).id;
    let d_c19_rad = srv19
        .find_unit(riki, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Dire
        })
        .unwrap();
    srv19.hero(riki).attack(d_c19_rad);
    srv19.wait_until(secs(3.0), "Riki kills enemy courier", |s| {
        s.courier(sven19).is_none()
    });
    assert!(srv19.events_for(riki).raw().iter().any(|e| matches!(
        e.kind,
        EventKind::Died { killer: Some(k), .. } if k == riki_id
    )));
    assert!(srv19.player(riki).xp > xp_before);
}
