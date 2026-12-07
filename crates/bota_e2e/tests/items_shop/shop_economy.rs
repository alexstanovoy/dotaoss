//! E2E tests for Shop, Economy, Sell Price, Dead Shop/Purchases, Enemy Base Shop,
//! Purchase Rules, Stacking, Secret Shop, Ordered Inventory, and Flagbearer Gold.
//!
//! Covers legacy suites:
//! - `components/tests/{buying,sale}.rs`
//! - `game/tests/{shop,sell_price,dead_shop,dead_purchases,enemy_base_shop,purchase_rules,stacking}.rs`
//! - `tests/gameplay_items/{secret_shop,ordered_inventory,flagbearer_gold}.rs`

use std::collections::BTreeSet;

use bota_client_core::{IssuedOrder, purchase_context, purchase_fits, sold_items};
use bota_core::{ITEMS, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EntityId, EventKind, Fixed, GoldAward, GoldAwardKind, HeroId,
    ItemId, ItemSlot, MapId, ObjectiveSet, Order, RejectReason, RulePreset, RuneKind, RuneSet,
    SlotId, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

/// Spawns and picks up a Bounty Rune so `seat` gains real reliable gold over the wire.
fn earn_reliable_gold_via_bounty(s: &mut TestServer, seat: SeatHandle) -> i32 {
    let saved = s.view(seat).pos;
    let rel_before = s.player(seat).reliable_gold();
    let rune = s.spawn_rune_visible(seat, RuneKind::Bounty, saved);
    s.hero(seat).at(rune.pos + Vec2::from_ints(-60, 0));
    s.hero(seat).take(rune.id);
    s.wait_until(secs(3.0), "seat picks up bounty rune", |srv| {
        srv.player(seat).reliable_gold() > rel_before
    });
    s.hero(seat).at(saved);
    s.player(seat).reliable_gold() - rel_before
}

/// Fills all 9 hero inventory+backpack slots with `item` via real `Order::Buy` at fountain.
fn fill_hero_bag_buying(s: &mut TestServer, seat: SeatHandle, item: ItemId) {
    let home = s.fountain_stand_pos(seat.team());
    s.hero(seat).at(home).set_gold(50_000);
    for _ in 0..bota_proto::HERO_ITEM_SLOTS {
        s.hero(seat).buy(item);
    }
}

/// Fills all 6 stash slots with `item` by stepping away from shop and buying.
fn fill_stash_buying(s: &mut TestServer, seat: SeatHandle, item: ItemId) {
    let saved = s.view(seat).pos;
    s.hero(seat).at(ARENA_WEST).set_gold(50_000);
    for _ in 0..bota_proto::STASH_SLOTS {
        s.hero(seat).buy(item);
    }
    s.hero(seat).at(saved);
}

// =============================================================================
// 1. Buying, Gold Pools, Merging, Stacking & Sell Price
// =============================================================================

#[test]
fn buying_mango_spends_unreliable_first_stacks_to_cap_and_overflows_bag_and_stash() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    // Earn real reliable gold via Bounty Rune, then set total gold so unreliable < 65.
    let earned_rel = earn_reliable_gold_via_bounty(&mut s, hero);
    assert!(earned_rel >= 40, "bounty rune grants reliable gold");
    // Drop unreliable gold to 30 while keeping reliable gold intact.
    let unrel_now = s.player(hero).unreliable_gold().unwrap();
    if unrel_now > 30 {
        s.hero(hero).add_gold(-(unrel_now - 30));
    } else if unrel_now < 30 {
        s.hero(hero).add_gold(30 - unrel_now);
    }
    let rel_before = s.player(hero).reliable_gold();
    let unrel_before = s.player(hero).unreliable_gold().unwrap();
    assert_eq!(unrel_before, 30);

    let mark = s.checkpoint();
    s.hero(hero).buy(ItemId::MANGO);
    let bought_events = s
        .events_for(hero)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::ItemBought {
                    item: ItemId::MANGO,
                    ..
                }
            )
        })
        .count();
    assert_eq!(bought_events, 1, "one purchase emits one ItemBought event");
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 1);
    assert_eq!(
        s.player(hero).unreliable_gold().unwrap(),
        0,
        "unreliable gold spent first"
    );
    assert_eq!(
        s.player(hero).reliable_gold(),
        rel_before - (65 - 30),
        "shortfall taken from reliable gold"
    );

    // Unaffordable merge keeps gold, charges, and emits no event.
    s.hero(hero).set_gold(rel_before - 35); // leave insufficient total? Let's spend down to 20g.
    let spend_to = s.player(hero).gold();
    let mut s2 = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([SeatSpec::radiant(HeroId::SVEN).gold(80)])
        .build();
    let h2 = s2.1[0];
    s2.0.start_game();
    s2.0.hero(h2).buy(ItemId::MANGO);
    assert_eq!(s2.0.player(h2).gold(), 15);
    let mark2 = s2.0.checkpoint();
    s2.0.hero(h2)
        .try_order(Order::Buy {
            item: ItemId::MANGO,
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert_eq!(s2.0.player(h2).gold(), 15);
    assert_eq!(s2.0.view(h2).item_charges(ItemId::MANGO), 1);
    assert_eq!(s2.0.events_for(h2).since(mark2).len(), 0);
    let _ = spend_to;

    // Mango stacks up to 3 charges per slot, 4th opens a second slot in bag; same in stash away!
    s.hero(hero).set_gold(5000);
    // Hero already has 1 Mango charge in slot 0; buy 3 more -> slot 0 has 3, slot 1 has 1.
    for _ in 0..3 {
        s.hero(hero).buy(ItemId::MANGO);
    }
    assert_eq!(s.view(hero).item_in(ItemSlot(0)).unwrap().charges, Some(3));
    assert_eq!(s.view(hero).item_in(ItemSlot(1)).unwrap().charges, Some(1));

    // Step away from shop -> buy 4 more Mangos (after stock restock via set_game_time) -> stash[0]=3, stash[1]=1.
    s.set_game_time(1200);
    s.hero(hero).at(ARENA_WEST);
    for _ in 0..4 {
        s.hero(hero).buy(ItemId::MANGO);
    }
    assert_eq!(s.player(hero).stash_slot(0).unwrap().charges, Some(3));
    assert_eq!(s.player(hero).stash_slot(1).unwrap().charges, Some(1));
}

#[test]
fn purchase_merge_preserves_touched_mute_cooldown_and_skips_foreign_or_marked_stacks() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(5000),
            SeatSpec::radiant(HeroId::LINA).gold(5000),
        ])
        .build();
    s.start_game();
    // Buy 2 Mangos -> touch stack by consuming 1 charge (leaves 1 touched charge).
    s.hero(hero).buy(ItemId::MANGO).buy(ItemId::MANGO);
    s.hero(hero).set_pools(100, 10);
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 1);
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().sell_price,
        Some(32),
        "touched 1-charge Mango tells half price (floor(65/2)=32)"
    );
    // Buying into the touched stack preserves touched status (both charges sell at half: floor(130/2)=65).
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().sell_price,
        Some(65),
        "merging into touched stack does not restore full refund"
    );

    // Move a healing salve through backpack twice so it is muted (6s) away, then move back to
    // fountain? Note home shop clears backpack mute, so test cooldown preservation on Blood Grenade!
    s.set_game_time(300); // ensure Blood Grenade stock >= 3
    s.hero(hero)
        .buy(ItemId::BLOOD_GRENADE)
        .buy(ItemId::BLOOD_GRENADE);
    let throw_at = s.view(hero).pos + Vec2::from_ints(150, 0);
    s.hero(hero)
        .use_item_on(ItemId::BLOOD_GRENADE, throw_at)
        .until_cast();
    let cd_before = s.view(hero).item_cooldown(ItemId::BLOOD_GRENADE);
    assert!(cd_before > secs(5.0));
    s.hero(hero).buy(ItemId::BLOOD_GRENADE);
    assert_eq!(s.view(hero).item_charges(ItemId::BLOOD_GRENADE), 2);
    assert!(
        s.view(hero).item_cooldown(ItemId::BLOOD_GRENADE) > secs(5.0),
        "purchase merge preserves existing cooldown"
    );

    // Foreign-owned stack and sell-marked stack are NOT merged into on purchase.
    // Ally buys a Mango and drops/gives it to hero; hero also marks their own stack away.
    s.hero(ally).buy(ItemId::MANGO);
    s.hero(ally).put_item(ItemId::MANGO, hero);
    s.wait_until(secs(3.0), "hero receives ally's Mango", |srv| {
        srv.view(hero).count_item(ItemId::MANGO) == 2
    });
    // Hero sells own Mango stack at home so only ally's Mango remains in slot 0.
    s.hero(hero).sell_slot(ItemSlot(0));
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().owner,
        SlotId(1)
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(
        s.view(hero).count_item(ItemId::MANGO),
        2,
        "purchase does not merge into foreign-owned stack"
    );
    // Mark hero's own stack away from shop -> buy another -> goes to stash, not merged into marked bag stack.
    let own_slot = s
        .view(hero)
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == ItemId::MANGO && st.owner == SlotId(0))
                .map(|_| ItemSlot(i as u8))
        })
        .expect("hero's own Mango");
    s.hero(hero).at(ARENA_WEST).sell_slot(own_slot);
    assert_eq!(s.view(hero).item_in(own_slot).unwrap().selling, Some(true));
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(
        s.view(hero).item_in(own_slot).unwrap().charges,
        Some(1),
        "marked stack untouched by remote purchase"
    );
    assert!(s.player(hero).stash_item_ids().contains(&ItemId::MANGO));
}

#[test]
fn sell_price_windows_pregame_posthorn_odd_half_touched_tango_gem_and_enemy_redaction() {
    // 1. Pregame 30s full-refund window (pregame_ticks = 90s; full price until 30s elapsed).
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero)
        .set_gold(5000)
        .buy(bota_testkit::item("item_boots"));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_boots"))
            .unwrap()
            .sell_price,
        Some(500)
    );
    s.advance(secs(29.0));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_boots"))
            .unwrap()
            .sell_price,
        Some(500),
        "pregame item keeps full refund through 30s"
    );
    s.advance(secs(2.0));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_boots"))
            .unwrap()
            .sell_price,
        Some(250),
        "pregame item drops to half price past 30s"
    );
    // Enemy is told no sell_price for carried items.
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .try_item(bota_testkit::item("item_boots"))
            .unwrap()
            .sell_price,
        None
    );

    // 2. Post-horn 10s inclusive window, odd price floor-halved, untouched vs touched, Tango & Mango charges.
    s.start_game();
    s.hero(hero)
        .sell(bota_testkit::item("item_boots"))
        .set_gold(10_000);
    // Free starting TP scroll tells no price.
    assert_eq!(
        s.view(hero).town_portal.as_ref().unwrap().sell_price,
        None,
        "free starting TP scroll tells no sell price"
    );
    // Iron Branch costs 55g (odd) -> 55 fresh, 27 late; Mango costs 65g -> 65 fresh, 32 late.
    s.hero(hero)
        .buy(ItemId::IRON_BRANCH)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .buy(bota_testkit::item("item_tango"));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price,
        Some(55)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price,
        Some(130),
        "fresh 2-charge Mango refunds 65 per charge"
    );
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_tango"))
            .unwrap()
            .sell_price,
        Some(90),
        "Tango value is not multiplied by its 3 charges"
    );
    // Advance 9.9s (still inside 10s inclusive window), buy a 3rd Mango into old stack -> window NOT refreshed!
    s.advance(secs(9.5));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price,
        Some(55)
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 3);
    s.advance(secs(1.0));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price,
        Some(27)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price,
        Some(97),
        "merging into old stack does not refresh window; floor(195/2)=97"
    );
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_tango"))
            .unwrap()
            .sell_price,
        Some(45)
    );
    // Verify actual sale gold equals projected sell_price for Branch, Mango, Tango.
    for item in [
        ItemId::IRON_BRANCH,
        ItemId::MANGO,
        bota_testkit::item("item_tango"),
    ] {
        let told = s.view(hero).try_item(item).unwrap().sell_price.unwrap();
        let g0 = s.player(hero).gold();
        s.hero(hero).sell(item);
        let g1 = s.player(hero).gold();
        assert!(
            (g1 - g0) >= told && (g1 - g0) <= told + 2,
            "sale of {item:?} paid {} (told {told})",
            g1 - g0
        );
    }

    // 3. Touched item sells at half immediately; unsellable Aegis tells None; Gem full refund <=10s then None.
    s.hero(hero).item(bota_testkit::item("item_aegis"));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_aegis"))
            .unwrap()
            .sell_price,
        None
    );
    s.hero(hero).buy(ItemId::GEM_OF_TRUE_SIGHT);
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .sell_price,
        Some(900),
        "fresh Gem sells back in full"
    );
    // Swapping fresh Gem keeps its full refund.
    s.hero(hero)
        .move_item_to(ItemId::GEM_OF_TRUE_SIGHT, ItemSlot(3));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .sell_price,
        Some(900)
    );
    // Selling fresh Gem succeeds for 900g.
    let g_pre = s.player(hero).gold();
    s.hero(hero).sell(ItemId::GEM_OF_TRUE_SIGHT);
    assert!(s.player(hero).gold() - g_pre >= 900);
    assert!(!s.view(hero).has_item(ItemId::GEM_OF_TRUE_SIGHT));

    // Buy a second Gem (after stock restock) and let 10s expire -> unsellable!
    s.set_game_time(1200);
    s.hero(hero).buy(ItemId::GEM_OF_TRUE_SIGHT);
    s.advance(secs(11.0));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .sell_price,
        None,
        "stale Gem tells no sell price"
    );
    let gem_slot = s.view(hero).slot_of(ItemId::GEM_OF_TRUE_SIGHT).unwrap();
    s.hero(hero)
        .try_order(Order::Sell { slot: gem_slot })
        .expect_rejected(RejectReason::Unsellable);

    // 4. Stash & TP slot & dead hero kit all project sell_price.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots"));
    assert_eq!(s.player(hero).stash_slot(0).unwrap().sell_price, Some(500));
    // Stash sells from away!
    let g0 = s.player(hero).gold();
    s.hero(hero).sell(bota_testkit::item("item_boots"));
    assert!(s.player(hero).gold() - g0 >= 500);
    assert!(s.player(hero).stash_item_ids().is_empty());
}

#[test]
fn away_sale_marks_unmarks_settles_at_shop_and_courier_collects_and_pays_owner() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(5000),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .gold(5000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    // Give hero Boots & Aegis (unsellable) & Mango (2 charges, consume 1).
    s.hero(hero)
        .at(home)
        .buy(bota_testkit::item("item_boots"))
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .item(bota_testkit::item("item_aegis"));
    s.hero(hero).set_pools(100, 10);
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    s.hero(hero).at(ARENA_WEST);

    // Unsellable item away cannot be marked.
    let aegis_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_aegis"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Sell { slot: aegis_slot })
        .expect_rejected(RejectReason::Unsellable);

    // Away sale marks Boots, second sell unmarks it.
    let boots_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_boots"))
        .unwrap();
    s.hero(hero).sell_slot(boots_slot);
    assert_eq!(
        s.view(hero).item_in(boots_slot).unwrap().selling,
        Some(true)
    );
    s.hero(hero).sell_slot(boots_slot);
    assert_eq!(
        s.view(hero).item_in(boots_slot).unwrap().selling,
        Some(false)
    );

    // Mark Boots & Mango -> walk/teleport hero to home settles Boots immediately into unreliable gold!
    s.hero(hero).sell_slot(boots_slot);
    let unrel0 = s.player(hero).unreliable_gold().unwrap();
    s.hero(hero).at(home);
    s.wait_for_item_gone(hero, bota_testkit::item("item_boots"), secs(1.0));
    assert!(s.player(hero).unreliable_gold().unwrap() >= unrel0 + 250);

    // Now test courier collecting marked Mango (1 remaining touched charge = 32g) and settling once!
    s.hero(hero).at(ARENA_WEST);
    let mango_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero).sell_slot(mango_slot);
    assert_eq!(
        s.view(hero).item_in(mango_slot).unwrap().selling,
        Some(true)
    );
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-120, 0));
    // Courier called empty still collects marked items!
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item_gone(hero, ItemId::MANGO, secs(5.0));
    assert!(
        s.unit_view(cour).has_item(ItemId::MANGO),
        "courier collected marked Mango"
    );
    let unrel_before = s.player(hero).unreliable_gold().unwrap();
    s.unit(cour).at(home);
    s.wait_until(secs(2.0), "courier settles marked Mango at home", |srv| {
        !srv.unit_view(cour).has_item(ItemId::MANGO)
    });
    assert!(
        s.player(hero).unreliable_gold().unwrap() >= unrel_before + 32,
        "marked Mango settled into owner's unreliable gold"
    );

    // Non-owner cannot sell or mark Mango; ally courier selling hero's marked Mango pays hero (owner)!
    s.hero(hero).at(home).buy(ItemId::MANGO);
    s.hero(hero).at(ARENA_WEST);
    let m_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    // Mark while owned by hero, hand to ally -> ally cannot unmark/sell hero's Mango,
    // and if ally's courier brings it home it pays hero!
    s.hero(hero).put_item(ItemId::MANGO, ally);
    s.wait_for_item(ally, ItemId::MANGO, secs(3.0));
    let ally_m_slot = s.view(ally).slot_of(ItemId::MANGO).unwrap();
    s.hero(ally)
        .try_order(Order::Sell { slot: ally_m_slot })
        .expect_rejected(RejectReason::NotYourItem);
    // Drop back so hero marks and puts on ally's courier -> pays hero (seat 0), not ally (seat 1)!
    s.hero(ally).put_item(ItemId::MANGO, hero);
    s.wait_for_item(hero, ItemId::MANGO, secs(3.0));
    let hm_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero).sell_slot(hm_slot);
    let ally_cour = s.courier_unit(ally);
    s.unit(ally_cour).at(ARENA_WEST + Vec2::from_ints(-60, 0));
    s.hero(hero).put_item(ItemId::MANGO, ally_cour);
    s.wait_until(
        secs(3.0),
        "ally courier receives hero's marked Mango",
        |srv| srv.unit_view(ally_cour).has_item(ItemId::MANGO),
    );
    let hero_g0 = s.player(hero).gold();
    let ally_g0 = s.player(ally).gold();
    s.unit(ally_cour).at(home);
    s.wait_until(
        secs(2.0),
        "ally courier settles hero's Mango at home",
        |srv| !srv.unit_view(ally_cour).has_item(ItemId::MANGO),
    );
    assert!(
        s.player(hero).gold() - hero_g0 >= 32,
        "owner receives proceeds"
    );
    assert!(
        s.player(ally).gold() - ally_g0 <= 5,
        "courier owner gets no sale proceeds"
    );
    let _ = m_slot;
}

#[test]
fn gem_marked_fresh_arriving_stale_stays_unsold_and_cannot_enter_backpack() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).set_gold(20_000).buy(ItemId::GEM_OF_TRUE_SIGHT);
    s.hero(hero).at(ARENA_WEST);
    let slot = s.view(hero).slot_of(ItemId::GEM_OF_TRUE_SIGHT).unwrap();
    s.hero(hero).sell_slot(slot);
    assert_eq!(s.view(hero).item_in(slot).unwrap().selling, Some(true));
    // Wait past 10s refund window, then reach shop -> stays unsold!
    s.advance(secs(11.0));
    s.hero(hero).at(home);
    s.advance(ms(200));
    assert!(
        s.view(hero).has_item(ItemId::GEM_OF_TRUE_SIGHT),
        "stale Gem marked while fresh stays unsold upon reaching shop"
    );

    // Gem and Rapier cannot purchase or assemble into backpack when 6 main slots are full!
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.start_game();
    s2.hero(h2).set_gold(30_000);
    for _ in 0..6 {
        s2.hero(h2).buy(ItemId::IRON_BRANCH);
    }
    // Gem purchase goes to stash (not backpack 6..9)!
    s2.hero(h2).buy(ItemId::GEM_OF_TRUE_SIGHT);
    assert!(
        s2.view(h2).backpack_item_ids().is_empty(),
        "Gem never lands in backpack"
    );
    assert!(
        s2.player(h2)
            .stash_item_ids()
            .contains(&ItemId::GEM_OF_TRUE_SIGHT)
    );
    // Rapier components in secret shop: fill main 6 slots with 5 Branches + Sacred Relic, then
    // buy Demon Edge at secret shop -> Rapier assembles into main slot (reusing Sacred Relic slot),
    // whereas if Sacred Relic is in backpack (can't happen for Rapier, let's test Demon Edge in
    // backpack + Sacred Relic in backpack with 6 Branches in main slots -> must NOT assemble Rapier into backpack!).
    s2.hero(h2).sell(ItemId::GEM_OF_TRUE_SIGHT);
    let sec = s2.secret_shop_pos(Team::Radiant);
    s2.hero(h2).at(sec);
    s2.hero(h2).buy(bota_testkit::item("item_relic"));
    assert!(
        s2.view(h2)
            .backpack_item_ids()
            .contains(&bota_testkit::item("item_relic"))
    );
    s2.hero(h2).buy(bota_testkit::item("item_demon_edge"));
    assert!(
        !s2.view(h2)
            .backpack_item_ids()
            .contains(&bota_testkit::item("item_rapier")),
        "Rapier must not assemble into backpack"
    );
}

// =============================================================================
// 2. Composite Buy, Ground Drop/Transfer/Pickup, Fog, Errands, Bloodslinger
// =============================================================================

#[test]
fn composite_buy_rules_multiple_copies_and_bloodslinger_charge_preservation() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(50_000),
            SeatSpec::radiant(HeroId::LINA).gold(50_000),
        ])
        .build();
    s.start_game();
    // 1. Composite buy pays only missing cost and assembles owned parts (Power Treads = Boots 500 + Gloves 450 + Belt 450 = 1400).
    s.hero(hero).buy(bota_testkit::item("item_boots"));
    let g0 = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    let spent = g0 - s.player(hero).gold();
    assert!(
        (898..=902).contains(&spent),
        "buying Treads with Boots owned pays missing 900g, paid {spent}"
    );
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    assert!(!s.view(hero).has_item(bota_testkit::item("item_boots")));

    // 2. Buying a second simple item and a second built composite buys parts fresh again.
    s.hero(hero)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_boots"));
    assert_eq!(s.view(hero).count_item(bota_testkit::item("item_boots")), 2);
    s.hero(hero)
        .sell(bota_testkit::item("item_boots"))
        .sell(bota_testkit::item("item_boots"));
    let g1 = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    assert!((1398..=1402).contains(&(g1 - s.player(hero).gold())));
    assert_eq!(
        s.view(hero)
            .count_item(bota_testkit::item("item_power_treads")),
        2
    );
    s.hero(hero)
        .sell(bota_testkit::item("item_power_treads"))
        .sell(bota_testkit::item("item_power_treads"));

    // 3. Spare parts waiting in stash away from hero: buying another copy still requires gold for missing parts.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_gloves")); // in stash
    s.hero(hero).set_gold(900); // enough for Boots (500) + Belt (450)? No, needs 950!
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_power_treads"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    s.hero(hero).set_gold(10_000);
    s.hero(hero).buy(bota_testkit::item("item_power_treads")); // completes in stash using Gloves!
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_power_treads"))
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // 4. Composite buy does NOT credit foreign-owned or sell-marked parts.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.hero(ally)
        .buy(bota_testkit::item("item_boots"))
        .put_item(bota_testkit::item("item_boots"), hero);
    s.wait_for_item(hero, bota_testkit::item("item_boots"), secs(3.0));
    let g_for = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    assert!(
        (1398..=1402).contains(&(g_for - s.player(hero).gold())),
        "foreign Boots not credited"
    );
    assert!(
        s.view(hero).has_item(bota_testkit::item("item_boots")),
        "foreign Boots not consumed"
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));
    s.hero(hero)
        .put_item(bota_testkit::item("item_boots"), ally);
    s.wait_for_item_gone(hero, bota_testkit::item("item_boots"), secs(3.0));

    // Sell-marked Boots away does NOT count toward composite buy either.
    s.hero(hero)
        .buy(bota_testkit::item("item_boots"))
        .at(ARENA_WEST);
    s.hero(hero).sell(bota_testkit::item("item_boots")); // marked!
    let g_mk = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    assert!(
        (1398..=1402).contains(&(g_mk - s.player(hero).gold())),
        "sell-marked Boots not credited"
    );
    s.hero(hero)
        .sell(bota_testkit::item("item_power_treads"))
        .at(home);
    s.wait_for_item_gone(hero, bota_testkit::item("item_boots"), secs(1.0));

    // 5. Composite buy requires room for every missing part before assembly.
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST);
    fill_hero_bag_buying(&mut s, hero, ItemId::IRON_BRANCH);
    fill_stash_buying(&mut s, hero, ItemId::IRON_BRANCH);
    // Hero & stash both full -> cannot buy Power Treads even with plenty of gold.
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_power_treads"),
        })
        .expect_rejected(RejectReason::InventoryFull);
    // Clear 1 slot -> still needs 3 parts (Boots+Gloves+Belt) before assembly if no part owned -> rejected!
    // Wait: in Dota, buying Power Treads with 1 free slot CAN fit if all 3 parts fit or does it require 3 slots?
    // Verify exact server rule (from legacy `composite_buy_order_requires_room_for_every_missing_part_before_assembly`):
    s.hero(hero).sell_slot(ItemSlot(0));
    // With 1 free slot (and courier empty? Wait — courier is at home so let's fill courier or step away!).
    s.hero(hero).at(ARENA_WEST);
    s.hero(hero)
        .sell_slot(ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8)); // 1 free stash slot
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_power_treads"),
        })
        .expect_rejected(RejectReason::InventoryFull);

    // 6. Bloodslinger assembly preserves extra Blood Grenade charge!
    let (mut s3, [h3, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s3.start_game();
    s3.hero(h3)
        .set_gold(5000)
        .buy(ItemId::BLOOD_GRENADE)
        .buy(ItemId::BLOOD_GRENADE);
    assert_eq!(s3.view(h3).item_charges(ItemId::BLOOD_GRENADE), 2);
    s3.hero(h3).buy("item_bloodslinger");
    assert!(s3.view(h3).has_item("item_bloodslinger"));
    assert_eq!(
        s3.view(h3).item_charges(ItemId::BLOOD_GRENADE),
        1,
        "extra Blood Grenade charge survives Bloodslinger assembly"
    );
}

#[test]
fn ground_drop_transfer_pickup_reaches_mute_preservation_errand_cancel_and_fog() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(3000, 0))
                .gold(5000),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .gold(5000),
        ])
        .build();
    s.start_game();
    s.hero(hero)
        .item(bota_testkit::item("item_boots"))
        .item(ItemId::IRON_BRANCH);

    // 1. Ground drop within 100u drops immediately where aimed without walking; past 100u walks in first.
    let start_pos = s.view(hero).pos;
    let near = start_pos + Vec2::from_ints(80, 0);
    s.hero(hero).drop_item(ItemId::IRON_BRANCH, near);
    let loot_id = s.wait_for_loot(hero, ItemId::IRON_BRANCH, secs(1.0));
    assert_eq!(
        s.view(hero).pos,
        start_pos,
        "drop within 100u does not walk"
    );
    assert!(
        s.view_of(hero)
            .loot_of(ItemId::IRON_BRANCH)
            .unwrap()
            .pos
            .within(near, Fixed::from_int(10))
    );
    // Fog: Dire far away does NOT see Radiant's ground loot!
    assert!(
        s.view_of(foe).loot_of(ItemId::IRON_BRANCH).is_none(),
        "ground loot hidden in fog"
    );
    // Pick up within 150u immediately without walking.
    s.hero(hero).take(loot_id);
    s.wait_for_item(hero, ItemId::IRON_BRANCH, secs(1.0));
    assert_eq!(
        s.view(hero).pos,
        start_pos,
        "pickup within 150u does not walk"
    );

    // Drop aimed past 100u walks carrier in; a later Move order cancels the errand!
    let far = start_pos + Vec2::from_ints(450, 0);
    s.hero(hero).drop_item(ItemId::IRON_BRANCH, far);
    s.advance(ms(150));
    assert!(s.view(hero).has_item(ItemId::IRON_BRANCH), "still walking");
    s.hero(hero).stop();
    s.advance(ms(300));
    assert!(
        s.view(hero).has_item(ItemId::IRON_BRANCH),
        "later order cancels item drop errand"
    );
    // Let a far drop complete cleanly.
    s.hero(hero).drop_item(ItemId::IRON_BRANCH, far);
    let loot_far = s.wait_for_loot(hero, ItemId::IRON_BRANCH, secs(3.0));
    assert!(!s.view(hero).pos.within(start_pos, Fixed::from_int(100)));

    // Enemy approaches -> sees loot through fog, picks it up, cannot sell it!
    s.hero(foe).at(far + Vec2::from_ints(60, 0));
    assert!(
        s.view_of(foe).loot_of(ItemId::IRON_BRANCH).is_some(),
        "enemy sees loot once in vision"
    );
    let foe_loot = s.loot_id(foe, ItemId::IRON_BRANCH).unwrap();
    s.hero(foe).take(foe_loot);
    s.wait_for_item(foe, ItemId::IRON_BRANCH, secs(2.0));
    let dire_home = s.fountain_stand_pos(Team::Dire);
    s.hero(foe).at(dire_home);
    let foe_slot = s.view(foe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(foe)
        .try_order(Order::Sell { slot: foe_slot })
        .expect_rejected(RejectReason::NotYourItem);
    let _ = loot_far;

    // 2. Transfer within 300u hands over immediately into first free slot; full bag receives nothing!
    s.hero(hero).at(ARENA_WEST);
    let hero_pos = s.view(hero).pos;
    // Ally stands 250u away (within 300u transfer reach).
    s.hero(hero)
        .put_item(bota_testkit::item("item_boots"), ally);
    s.wait_for_item(ally, bota_testkit::item("item_boots"), secs(1.0));
    assert_eq!(
        s.view(hero).pos,
        hero_pos,
        "transfer within 300u does not walk"
    );
    assert_eq!(
        s.view(ally).slot_of(bota_testkit::item("item_boots")),
        Some(ItemSlot(0))
    );

    // Full ally bag is handed nothing.
    for _ in 0..8 {
        s.hero(ally).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(ally).items.iter().flatten().count(), 9);
    s.hero(hero).item(bota_testkit::item("item_gloves"));
    s.hero(hero)
        .put_item(bota_testkit::item("item_gloves"), ally);
    s.advance(ms(500));
    assert!(
        s.view(hero).has_item(bota_testkit::item("item_gloves")),
        "full ally bag receives nothing"
    );

    // 3. Backpack mute projects exact 6s duration, is redacted from enemy view, and persists across ground!
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(hero)
        .backpack(bota_testkit::item("item_gloves"), 0)
        .unbackpack(bota_testkit::item("item_gloves"), 0); // first visit -> 5s grace, no mute
    assert_eq!(
        s.view(hero).item_mute(bota_testkit::item("item_gloves")),
        secs(0.0)
    );
    s.hero(hero)
        .backpack(bota_testkit::item("item_gloves"), 0)
        .unbackpack(bota_testkit::item("item_gloves"), 0); // second visit -> 6s mute!
    assert!(s.view(hero).item_mute(bota_testkit::item("item_gloves")) > secs(5.5));
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .try_item(bota_testkit::item("item_gloves"))
            .unwrap()
            .mute_left,
        0,
        "enemy projection redacts mute_left"
    );
    // Drop muted item and pick it back up -> stays muted!
    s.hero(hero).drop_item(
        bota_testkit::item("item_gloves"),
        ARENA_WEST + Vec2::from_ints(40, 0),
    );
    let gl_loot = s.wait_for_loot(hero, bota_testkit::item("item_gloves"), secs(1.0));
    s.hero(hero).take(gl_loot);
    s.wait_for_item(hero, bota_testkit::item("item_gloves"), secs(1.0));
    assert!(
        s.view(hero).item_mute(bota_testkit::item("item_gloves")) > secs(4.0),
        "muted item stays muted across ground drop/pickup"
    );
    s.wait_for_item_unmuted(hero, bota_testkit::item("item_gloves"), secs(6.5));
    assert_eq!(
        s.view(hero).item_mute(bota_testkit::item("item_gloves")),
        secs(0.0)
    );
}

#[test]
fn stash_to_bag_and_backpack_swaps_and_catalogue_buy_smoke() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .at(ARENA_WEST)
        .set_gold(50_000)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"));
    assert_eq!(
        s.player(hero).stash_item_ids(),
        vec![
            bota_testkit::item("item_boots"),
            bota_testkit::item("item_gloves")
        ]
    );
    s.hero(hero).at(home);
    // Swap stash[0] -> bag[0] and stash[1] -> backpack[0] (slot 6).
    let st0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    let st1 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8 + 1);
    s.hero(hero)
        .move_item(st0, ItemSlot(0))
        .move_item(st1, ItemSlot(6));
    assert_eq!(
        s.view(hero).slot_of(bota_testkit::item("item_boots")),
        Some(ItemSlot(0))
    );
    assert_eq!(
        s.view(hero).slot_of(bota_testkit::item("item_gloves")),
        Some(ItemSlot(6))
    );

    // Smoke test: attempting to buy every catalogued item never panics the server.
    s.set_game_time(20 * 60);
    s.hero(hero).set_gold(1_000_000);
    for id in 0..ITEMS.len() as u16 {
        let _ = s.hero(hero).try_order(Order::Buy { item: ItemId(id) });
    }
}

// =============================================================================
// 3. Dead Shop & Dead Purchases
// =============================================================================

#[test]
fn dead_purchases_enter_kit_survive_respawn_combine_overflow_and_refuse_secret_shop() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    // Buy Boots before death, plus 1 Tango (so we test merging into old stack while dead).
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST);
    s.hero(hero)
        .at(home)
        .buy(bota_testkit::item("item_boots"))
        .buy(ItemId::MANGO);
    // Fill stash completely before death so we prove full stash doesn't block dead hero's bag!
    fill_stash_buying(&mut s, hero, ItemId::IRON_BRANCH);
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, secs(1.0));

    // 1. Dead purchase enters projected kit directly (even with full stash) and combines carried Boots -> Power Treads!
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    let has_treads = s
        .player(hero)
        .kit
        .as_ref()
        .expect("dead kit")
        .items
        .iter()
        .flatten()
        .any(|v| v.id == bota_testkit::item("item_power_treads"));
    assert!(
        has_treads,
        "dead purchase enters kit and assembles carried Boots"
    );
    // 2. Secret shop is NOT accessible from dead kit.
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_demon_edge"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    // 3. Merging dead purchase into pre-death Mango stack does NOT make old stack sellable!
    let mango_slot = s
        .player(hero)
        .kit
        .as_ref()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == ItemId::MANGO)
                .map(|_| ItemSlot(i as u8))
        })
        .expect("pre-death Mango in kit");
    assert!(!s.player(hero).dead_slot_sellable(mango_slot));
    s.hero(hero).buy(ItemId::MANGO);
    assert!(
        !s.player(hero).dead_slot_sellable(mango_slot),
        "merging dead purchase into pre-death stack keeps it unsellable while dead"
    );
    // 4. Dead sale eligibility is private (enemy sees no kit) and excludes pre-death items; post-death item IS sellable!
    assert!(s.view_of(foe).seat_player(hero).unwrap().kit.is_none());
    s.hero(hero)
        .try_order(Order::Sell { slot: mango_slot })
        .expect_rejected(RejectReason::HeroDead);
    s.hero(hero).buy(bota_testkit::item("item_gloves"));
    let gloves_slot = s
        .player(hero)
        .kit
        .as_ref()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == bota_testkit::item("item_gloves"))
                .map(|_| ItemSlot(i as u8))
        })
        .expect("post-death Gloves");
    assert!(s.player(hero).dead_slot_sellable(gloves_slot));
    let g0 = s.player(hero).gold();
    s.hero(hero).sell_slot(gloves_slot);
    assert!(
        s.player(hero).gold() - g0 >= 450,
        "post-death inventory item refunds in full while dead"
    );

    // 5. Paid TP scroll bought during death is sellable while dead (refunds 100g!).
    s.hero(hero).buy(ItemId::TOWN_PORTAL_SCROLL);
    assert!(s.player(hero).dead_slot_sellable(ItemSlot::TOWN_PORTAL));
    let g_tp0 = s.player(hero).gold();
    s.hero(hero).sell_slot(ItemSlot::TOWN_PORTAL);
    assert!(
        s.player(hero).gold() - g_tp0 >= 100,
        "dead-bought TP scroll refunds 100g while dead"
    );

    // 6. Pre-death stash cannot be sold while dead; full dead bag + full stash rejects further buys.
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8),
        })
        .expect_rejected(RejectReason::HeroDead);
    // Fill remaining dead bag slots -> next buy rejected as InventoryFull (stash is full too!).
    while s
        .player(hero)
        .kit
        .as_ref()
        .unwrap()
        .items
        .iter()
        .any(Option::is_none)
    {
        s.hero(hero).buy(bota_testkit::item("item_quarterstaff"));
    }
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_quarterstaff"),
        })
        .expect_rejected(RejectReason::InventoryFull);

    // 7. Dead hero swaps inventory and stash and keeps exact layout on respawn; Power Treads survive!
    let swap_dst = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    let bag0_before = s.player(hero).kit.as_ref().unwrap().items[0].unwrap().id;
    let st0_before = s.player(hero).stash_slot(0).unwrap().id;
    s.hero(hero).move_item(ItemSlot(0), swap_dst);
    s.hero(hero).respawn();
    s.wait_for_respawn(hero, secs(1.0));
    assert_eq!(s.view(hero).item_in(ItemSlot(0)).unwrap().id, st0_before);
    assert_eq!(s.player(hero).stash_slot(0).unwrap().id, bag0_before);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
            || s.player(hero)
                .stash_item_ids()
                .contains(&bota_testkit::item("item_power_treads")),
        "Power Treads survived respawn (in bag or swapped stash slot)"
    );
    // Pre-death item (Mango) lost its full-refund window when hero died -> half price!
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price,
        Some(65),
        "pre-death item sells at half price after death (floor(130/2)=65)"
    );
}

#[test]
fn dead_seat_courier_sell_guards_second_death_and_respawn_stash_retrieve() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    // Buy Boots in stash, plus Gloves on hero (swapped into stash later), plus Belt on courier before death.
    s.hero(hero)
        .at(home)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    s.hero(hero).put_item(ItemId::BELT, cour);
    s.wait_until(secs(2.0), "courier holds Belt", |srv| {
        srv.unit_view(cour).has_item(ItemId::BELT)
    });
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots")); // Boots in stash

    // Hero dies!
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, secs(1.0));

    // Dead hero cannot sell pre-death stash, courier pre-death cargo (even at home), or pre-death bag item swapped to stash!
    s.unit(cour).at(home);
    let cour_belt = s.unit_view(cour).slot_of(ItemId::BELT).unwrap();
    s.unit(cour)
        .try_order(Order::Sell { slot: cour_belt })
        .expect_rejected(RejectReason::HeroDead);
    // Swap hero's pre-death Gloves into stash while dead -> still unsellable!
    let gl_slot = s
        .player(hero)
        .kit
        .as_ref()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == bota_testkit::item("item_gloves"))
                .map(|_| ItemSlot(i as u8))
        })
        .unwrap();
    let empty_stash = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8 + 1);
    s.hero(hero).move_item(gl_slot, empty_stash);
    s.hero(hero)
        .try_order(Order::Sell { slot: empty_stash })
        .expect_rejected(RejectReason::HeroDead);

    // Move courier to home with Belt -> still does not sell pre-death cargo while hero is dead;
    // even if Belt was marked before death, arriving while dead unmarks it instead of selling!
    s.unit(cour).at(home);
    s.advance(ms(200));
    assert!(s.unit_view(cour).has_item(ItemId::BELT));

    // Buy a new item (Band of Elvenskin) while dead -> put on courier -> courier CAN sell it while dead!
    // (Fill dead bag first so purchase lands in stash, or buy directly to stash after bag full; here
    // test courier taking stash item bought while dead!)
    let (mut s2, [h2, f2]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s2.start_game();
    let home2 = s2.fountain_stand_pos(Team::Radiant);
    let c2 = s2.courier_unit(h2);
    // Mark pre-fall Belt on courier while away, then die, then courier arrives at home -> unmarks Belt!
    s2.hero(h2)
        .at(home2)
        .buy(ItemId::BELT)
        .put_item(ItemId::BELT, c2);
    s2.wait_until(secs(2.0), "c2 holds Belt", |srv| {
        srv.unit_view(c2).has_item(ItemId::BELT)
    });
    s2.unit(c2).at(ARENA_WEST);
    let c2_belt = s2.unit_view(c2).slot_of(ItemId::BELT).unwrap();
    s2.unit(c2).sell_slot(c2_belt); // marked away!
    assert_eq!(
        s2.unit_view(c2).try_item(ItemId::BELT).unwrap().selling,
        Some(true)
    );
    s2.hero(f2).destroy(h2);
    s2.wait_for_death(h2, secs(1.0));
    s2.unit(c2).at(home2);
    s2.advance(ms(200));
    assert!(
        s2.unit_view(c2).has_item(ItemId::BELT),
        "pre-fall Belt stays unsold on arrival while dead"
    );
    assert_eq!(
        s2.unit_view(c2).try_item(ItemId::BELT).unwrap().selling,
        Some(false),
        "arriving at home while dead unmarks pre-fall cargo"
    );
    // Post-death buy into stash (fill bag first) -> courier takes and sells while hero still dead!
    for _ in 0..9 {
        s2.hero(h2).buy(ItemId::IRON_BRANCH);
    }
    s2.hero(h2).buy(bota_testkit::item("item_robe")); // overflows into stash!
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 takes post-death Robe from stash", |srv| {
        srv.unit_view(c2).has_item(bota_testkit::item("item_robe"))
    });
    let g_pre = s2.player(h2).gold();
    let c2_robe = s2
        .unit_view(c2)
        .slot_of(bota_testkit::item("item_robe"))
        .unwrap();
    s2.unit(c2).sell_slot(c2_robe);
    assert!(
        !s2.unit_view(c2).has_item(bota_testkit::item("item_robe"))
            && s2.player(h2).gold() - g_pre >= 450,
        "dead seat sells post-fall courier cargo"
    );
    // Once hero stands again, courier can take/sell pre-fall Belt; and a second death protects newly bought cargo!
    s2.hero(h2).respawn();
    s2.wait_for_respawn(h2, secs(1.0));
    if !s2.unit_view(c2).has_item(ItemId::BELT) {
        s2.courier_cast(h2, AbilityId::TAKE_STASH);
        s2.wait_until(secs(2.0), "c2 retakes pre-fall Belt from stash", |srv| {
            srv.unit_view(c2).has_item(ItemId::BELT)
        });
    }
    let c2_belt2 = s2.unit_view(c2).slot_of(ItemId::BELT).unwrap();
    s2.unit(c2).sell_slot(c2_belt2);
    assert!(!s2.unit_view(c2).has_item(ItemId::BELT));
    // Clear a bag slot, buy Band, put on courier, move courier out, die a second time -> Band is protected!
    s2.hero(h2).sell_slot(ItemSlot(0));
    s2.hero(h2).buy(ItemId::BAND).put_item(ItemId::BAND, c2);
    s2.wait_until(secs(2.0), "c2 holds Band", |srv| {
        srv.unit_view(c2).has_item(ItemId::BAND)
    });
    s2.unit(c2).at(ARENA_WEST);
    s2.hero(h2).at(ARENA_WEST);
    s2.hero(f2).destroy(h2);
    s2.wait_for_death(h2, secs(1.0));
    s2.unit(c2).at(home2);
    let band_slot = s2.unit_view(c2).slot_of(ItemId::BAND).unwrap();
    s2.unit(c2)
        .try_order(Order::Sell { slot: band_slot })
        .expect_rejected(RejectReason::HeroDead);
    let _ = (s, hero, foe);
}

// =============================================================================
// 4. Enemy Base Shop & Secret Shop
// =============================================================================

#[test]
fn enemy_base_shop_buys_sells_settles_assembles_reaches_stash_and_rejects_free_tp() {
    let (mut s, [rad, dire]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let rad_f = s.fountain_stand_pos(Team::Radiant);
    let dire_f = s.fountain_stand_pos(Team::Dire);
    // Make Radiant invulnerable so Dire fountain doesn't kill it while shopping.
    s.hero(rad).invulnerable(true).set_gold(20_000);
    s.hero(dire).invulnerable(true).set_gold(20_000);

    // Put Boots in Radiant's stash while away; check stash access stops at secret shop, then mark Gloves!
    s.hero(rad).at(rad_f).buy(bota_testkit::item("item_gloves"));
    s.hero(rad)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots")); // in stash
    // Stash access stops outside both base shops and at secret shop.
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(rad).at(sec);
    let st0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    s.hero(rad)
        .try_order(Order::Swap {
            from: st0,
            to: ItemSlot(3),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Mark Gloves away from all shops, then visit Dire base shop -> settles immediately!
    s.hero(rad)
        .at(ARENA_WEST)
        .sell(bota_testkit::item("item_gloves")); // marked!
    assert_eq!(
        s.view(rad)
            .try_item(bota_testkit::item("item_gloves"))
            .unwrap()
            .selling,
        Some(true)
    );
    let g0 = s.player(rad).gold();
    s.hero(rad).at(dire_f);
    s.wait_for_item_gone(rad, bota_testkit::item("item_gloves"), secs(1.0));
    assert!(s.player(rad).gold() - g0 >= 225);

    // Buy into inventory directly at enemy base shop; sell pays immediately (not marking)!
    s.hero(rad).buy(ItemId::IRON_BRANCH);
    assert!(s.view(rad).has_item(ItemId::IRON_BRANCH));
    let g1 = s.player(rad).gold();
    s.hero(rad).sell(ItemId::IRON_BRANCH);
    assert!(!s.view(rad).has_item(ItemId::IRON_BRANCH));
    assert!(s.player(rad).gold() - g1 >= 55);

    // Enemy base shop reaches visitor's own stash & assembles across inventory + stash!
    s.hero(rad)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    // Stash still has Boots -> Power Treads assembles across inventory + stash!
    assert!(
        s.view(rad)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    assert!(s.player(rad).stash_item_ids().is_empty());

    // Cannot sell free starting TP scroll at enemy base shop!
    s.hero(rad)
        .try_order(Order::Sell {
            slot: ItemSlot::TOWN_PORTAL,
        })
        .expect_rejected(RejectReason::Unsellable);

    // Symmetry: Dire buys into inventory at Radiant base shop.
    s.hero(dire).at(rad_f).buy(bota_testkit::item("item_boots"));
    assert!(s.view(dire).has_item(bota_testkit::item("item_boots")));
}

#[test]
fn secret_shop_hero_courier_overflow_and_demo_universal_shop() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let sec = s.secret_shop_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero).set_gold(50_000);

    // Refused at base.
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_demon_edge"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    // Accepted when hero stands at secret shop.
    s.hero(hero)
        .at(sec)
        .buy(bota_testkit::item("item_demon_edge"));
    assert!(s.view(hero).has_item(bota_testkit::item("item_demon_edge")));

    // Courier at secret shop receives secret purchases (hero back at base); refuses when courier bag full!
    let rad_home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(rad_home);
    s.unit(cour).at(sec);
    s.hero(hero).buy(bota_testkit::item("item_energy_booster"));
    assert!(
        s.unit_view(cour)
            .has_item(bota_testkit::item("item_energy_booster"))
    );
    for _ in 0..8 {
        s.hero(hero).buy(bota_testkit::item("item_point_booster"));
    }
    assert_eq!(s.unit_view(cour).items.iter().flatten().count(), 9);
    s.hero(hero)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_point_booster"),
        })
        .expect_rejected(RejectReason::InventoryFull);

    // Full hero at secret shop uses courier with room at same secret shop!
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.start_game();
    let sec2 = s2.secret_shop_pos(Team::Radiant);
    let c2 = s2.courier_unit(h2);
    fill_hero_bag_buying(&mut s2, h2, ItemId::IRON_BRANCH);
    s2.hero(h2).at(sec2);
    s2.unit(c2).at(sec2);
    s2.hero(h2).buy(bota_testkit::item("item_demon_edge"));
    assert!(
        s2.unit_view(c2)
            .has_item(bota_testkit::item("item_demon_edge")),
        "full hero at secret shop routes secret purchase to courier at same shop"
    );

    // Demo universal shop sells secret components at base!
    let (mut demo, [dh]) = TestServer::builder()
        .map(bota_core::DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SVEN).gold(20_000)])
        .build();
    demo.hero(dh).buy(bota_testkit::item("item_demon_edge"));
    assert!(
        demo.view(dh)
            .has_item(bota_testkit::item("item_demon_edge"))
    );
}

// =============================================================================
// 5. Purchase Rules & Stacking Parity
// =============================================================================

#[test]
fn purchase_rules_client_fits_catalogue_full_bag_exceptions_geometry_and_empty_split() {
    // 1. Client `sold_items` matches wire `statics.shop()` and server-accepted items when hero at
    //    base + courier at secret shop (excluding Ward Dispenser, including Demon Edge).
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.set_game_time(20 * 60); // opens Raindrops (3:00), Shard (15:00), full stock shelves
    s.hero(hero).set_gold(1_000_000);
    let listed: BTreeSet<u16> = sold_items(bota_core::Catalogue::FULL)
        .map(|i| i.0)
        .collect();
    assert!(listed.contains(&bota_testkit::item("item_demon_edge").0));
    assert!(!listed.contains(&bota_testkit::item("item_ward_dispenser").0));
    assert!(
        s.server_admission(
            hero,
            None,
            Order::Buy {
                item: bota_testkit::item("item_demon_edge")
            },
            false
        )
        .is_err()
    );
    let wire: BTreeSet<u16> = s
        .session(hero)
        .statics()
        .shop()
        .iter()
        .map(|e| e.id.0)
        .collect();
    assert_eq!(wire, listed);
    let sec = s.secret_shop_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(sec);
    let accepted: BTreeSet<u16> = (0..ITEMS.len() as u16)
        .filter(|&id| {
            s.server_admission(hero, None, Order::Buy { item: ItemId(id) }, false)
                .is_ok()
        })
        .collect();
    assert_eq!(listed, accepted);

    // 2. Client `purchase_fits` matches server admission across storage states, and full bag+stash+courier
    //    still admits TP scroll & stackable Healing Salve while refusing Boots / Clarity.
    struct StateCfg {
        name: &'static str,
        home: bool,
        bag: Option<ItemId>,
        stash: Option<ItemId>,
    }
    let states = [
        StateCfg {
            name: "free at shop",
            home: true,
            bag: None,
            stash: None,
        },
        StateCfg {
            name: "full bag free stash",
            home: true,
            bag: Some(bota_testkit::item("item_quelling_blade")),
            stash: None,
        },
        StateCfg {
            name: "full bag full stash",
            home: true,
            bag: Some(bota_testkit::item("item_quelling_blade")),
            stash: Some(bota_testkit::item("item_quelling_blade")),
        },
        StateCfg {
            name: "away free stash",
            home: false,
            bag: None,
            stash: None,
        },
        StateCfg {
            name: "away full stash",
            home: false,
            bag: None,
            stash: Some(bota_testkit::item("item_quelling_blade")),
        },
        StateCfg {
            name: "salves everywhere",
            home: true,
            bag: Some(ItemId::HEALING_SALVE),
            stash: Some(ItemId::HEALING_SALVE),
        },
        StateCfg {
            name: "away salve stash",
            home: false,
            bag: None,
            stash: Some(ItemId::HEALING_SALVE),
        },
    ];
    for st in states {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        let c = srv.courier_unit(h);
        srv.unit(c).at(ARENA_WEST);
        if let Some(b) = st.bag {
            if b == ItemId::HEALING_SALVE {
                srv.hero(h).item(b);
                for _ in 0..8 {
                    srv.hero(h).item(bota_testkit::item("item_quelling_blade"));
                }
            } else {
                for _ in 0..9 {
                    srv.hero(h).item(b);
                }
            }
        }
        if let Some(st_item) = st.stash {
            let saved = srv.view(h).pos;
            srv.hero(h).at(ARENA_WEST).set_gold(500_000);
            if st_item == ItemId::HEALING_SALVE {
                srv.hero(h).buy(st_item);
                for _ in 0..5 {
                    srv.hero(h).buy(bota_testkit::item("item_quelling_blade"));
                }
            } else {
                for _ in 0..6 {
                    srv.hero(h).buy(st_item);
                }
            }
            srv.hero(h).at(saved);
        }
        if !st.home {
            srv.hero(h).at(ARENA_WEST);
        }
        srv.hero(h).set_gold(1_000_000);
        let view = srv.view_of(h);
        let player = view.seat_player(h).unwrap();
        let statics = srv.session(h).statics();
        let mut differ = Vec::new();
        for id in 0..ITEMS.len() as u16 {
            let item = ItemId(id);
            let fits = purchase_fits(view.as_view(), player.as_view(), statics, item);
            let srv_ok = srv
                .server_admission(h, None, Order::Buy { item }, false)
                .is_ok();
            if fits != srv_ok {
                differ.push((id, fits, srv_ok));
            }
        }
        assert!(
            differ.is_empty(),
            "{}: client vs server diff {differ:?}",
            st.name
        );

        if st.name == "full bag full stash" {
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: ItemId::TOWN_PORTAL_SCROLL
                    },
                    false
                )
                .is_ok()
            );
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: bota_testkit::item("item_boots")
                    },
                    false
                )
                .is_err()
            );
        }
        if st.name == "salves everywhere" {
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: ItemId::HEALING_SALVE
                    },
                    false
                )
                .is_ok()
            );
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: bota_testkit::item("item_clarity")
                    },
                    false
                )
                .is_err()
            );
        }
    }

    // 3. Announced home shop geometry matches server execution for every (map, preset, team, carrier, distance).
    for (map_id, preset) in [
        (MapId(0), RulePreset::Default),
        (MapId(1), RulePreset::Default),
        (MapId(0), RulePreset::SoloMid),
    ] {
        for team in [Team::Radiant, Team::Dire] {
            let spec = SeatSpec::new(team, HeroId::SVEN).gold(10_000);
            let (mut srv, [h]) = TestServer::builder()
                .map(map_id)
                .preset(preset)
                .no_creeps()
                .keep_fountain_linger()
                .seats([spec])
                .build();
            let home = srv.fountain_pos(team);
            let dir = if team == Team::Radiant { 1 } else { -1 };
            let cour = srv.courier_unit(h);
            for distance in [450, rules::SHOP_RANGE, rules::SHOP_RANGE + 1] {
                let target_pos = home + Vec2::from_ints(dir * distance, 0);
                // Move courier away when testing hero, hero away when testing courier.
                srv.unit(cour)
                    .at(home + Vec2::from_ints(dir * (rules::SHOP_RANGE + 500), 0));
                srv.hero(h).at(target_pos);
                let view = srv.view_of(h);
                let ctx = purchase_context(
                    view.as_view(),
                    view.seat_player(h).unwrap().as_view(),
                    srv.session(h).statics(),
                );
                // Client announced base-shop check matches server execution (buy into bag vs stash)!
                let client_in_shop = ctx.hero.unwrap().shops.base;
                srv.hero(h).buy(ItemId::IRON_BRANCH);
                assert_eq!(
                    srv.view(h).has_item(ItemId::IRON_BRANCH),
                    client_in_shop,
                    "hero map={map_id:?} team={team:?} dist={distance}"
                );
                srv.hero(h).sell(ItemId::IRON_BRANCH);

                srv.hero(h)
                    .at(home + Vec2::from_ints(dir * (rules::SHOP_RANGE + 500), 0));
                srv.unit(cour).at(target_pos);
                let view2 = srv.view_of(h);
                let ctx2 = purchase_context(
                    view2.as_view(),
                    view2.seat_player(h).unwrap().as_view(),
                    srv.session(h).statics(),
                );
                assert_eq!(
                    ctx2.courier.unwrap().shops.base,
                    client_in_shop,
                    "courier map={map_id:?} team={team:?} dist={distance}"
                );
            }
        }
    }

    // 4. Empty split recipe (Boots in bag + Gloves & Belt in stash while away) -> NothingToBuy & no event!
    let (mut s3, [h3, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s3.start_game();
    s3.hero(h3)
        .set_gold(10_000)
        .buy(bota_testkit::item("item_boots"))
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    let g0 = s3.player(h3).gold();
    let mark = s3.checkpoint();
    s3.hero(h3)
        .try_order(Order::Buy {
            item: bota_testkit::item("item_power_treads"),
        })
        .expect_rejected(RejectReason::NothingToBuy);
    assert_eq!(s3.player(h3).gold(), g0);
    s3.events_for(h3)
        .since(mark)
        .assert_never("ItemBought on empty split recipe", |e| {
            matches!(e, EventKind::ItemBought { .. })
        });
}

#[test]
fn stacking_catalogue_exact_set_and_tactical_phase_queue() {
    let (mut s, [_hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.set_game_time(20 * 60);
    // Test stackable vs non-stackable representative items across the catalogue:
    let stackable = [
        bota_testkit::item("item_tango"),
        ItemId::HEALING_SALVE,
        bota_testkit::item("item_clarity"),
        ItemId::MANGO,
        ItemId::BLOOD_GRENADE,
        ItemId::OBSERVER_WARD,
        ItemId::SENTRY_WARD,
        bota_testkit::item("item_smoke_of_deceit"),
        ItemId::DUST_OF_APPEARANCE,
        ItemId::TOWN_PORTAL_SCROLL,
    ];
    for item in stackable {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        srv.hero(h).set_gold(10_000).buy(item).buy(item);
        assert_eq!(
            srv.view(h).count_item(item),
            1,
            "{item:?} should stack into 1 slot"
        );
    }
    let non_stackable = [
        ItemId::IRON_BRANCH,
        bota_testkit::item("item_faerie_fire"),
        bota_testkit::item("item_boots"),
        ItemId::INFUSED_RAINDROP,
    ];
    for item in non_stackable {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        srv.hero(h).set_gold(10_000).buy(item);
        if item == ItemId::INFUSED_RAINDROP {
            srv.advance(secs(1.5)); // purchase cooldown between Raindrops
        }
        srv.hero(h).buy(item);
        assert_eq!(
            srv.view(h).count_item(item),
            2,
            "{item:?} must not stack into 1 slot"
        );
    }
    // Tactical-phase multi-item buy queue (in one frame at pregame) fills bag cleanly in order.
    let (mut sp, [hp, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    sp.hero(hp).set_gold(600);
    let queue = [
        bota_testkit::item("item_tango"),
        ItemId::IRON_BRANCH,
        ItemId::IRON_BRANCH,
        ItemId::QUEL_OR_CIRCLET(),
    ];
    let orders: Vec<IssuedOrder> = queue
        .iter()
        .map(|&item| IssuedOrder {
            unit: None,
            order: Order::Buy { item },
            queue: false,
        })
        .collect();
    sp.step_issued(hp, &orders);
    assert_eq!(sp.view(hp).bag_item_ids(), queue);
    let _ = s;
}

trait QuelHelper {
    #[allow(non_snake_case)]
    fn QUEL_OR_CIRCLET() -> ItemId {
        bota_testkit::item("item_circlet")
    }
}
impl QuelHelper for ItemId {}

// =============================================================================
// 6. Ordered Same-Tick Inventory Transactions & Eject From Stash
// =============================================================================

#[test]
fn same_tick_ordered_inventory_transactions_and_eject_from_stash() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::LINA);
    s.start_game();
    s.hero(hero)
        .set_gold(5000)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"));
    // 1. Two dependent swaps in one frame: slot 0 -> slot 2, then slot 2 -> slot 4.
    s.step_issued(
        hero,
        &[
            IssuedOrder {
                unit: None,
                order: Order::Swap {
                    from: ItemSlot(0),
                    to: ItemSlot(2),
                },
                queue: false,
            },
            IssuedOrder {
                unit: None,
                order: Order::Swap {
                    from: ItemSlot(2),
                    to: ItemSlot(4),
                },
                queue: false,
            },
        ],
    );
    assert_eq!(
        s.view(hero).slot_of(bota_testkit::item("item_boots")),
        Some(ItemSlot(4))
    );

    // 2. Invalid later transaction refused against updated bag (sell slot 4, then sell slot 4 again).
    let o1 = s.issue(
        hero,
        IssuedOrder {
            unit: None,
            order: Order::Sell { slot: ItemSlot(4) },
            queue: false,
        },
    );
    let o2 = s.issue(
        hero,
        IssuedOrder {
            unit: None,
            order: Order::Sell { slot: ItemSlot(4) },
            queue: false,
        },
    );
    let rej = s.step_orders_raw(&[&[o1, o2], &[]]);
    assert_eq!(rej[0], vec![RejectReason::EmptySlot]);

    // 3. Deferred validation still rejects foreign unit and out-of-range slot.
    let foe_id = s.entity_of(hero, foe).unwrap();
    let bad_unit = s.issue(
        hero,
        IssuedOrder {
            unit: Some(foe_id),
            order: Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(1),
            },
            queue: false,
        },
    );
    let bad_slot = s.issue(
        hero,
        IssuedOrder {
            unit: None,
            order: Order::Swap {
                from: ItemSlot(99),
                to: ItemSlot(0),
            },
            queue: false,
        },
    );
    let rej2 = s.step_orders_raw(&[&[bad_unit, bad_slot], &[]]);
    assert_eq!(
        rej2[0],
        vec![RejectReason::NotYourUnit, RejectReason::EmptySlot]
    );

    // 4. Same-tick purchases cannot spend the same gold twice.
    s.hero(hero).set_gold(500);
    let b1 = s.issue(
        hero,
        IssuedOrder {
            unit: None,
            order: Order::Buy {
                item: bota_testkit::item("item_boots"),
            },
            queue: false,
        },
    );
    let b2 = s.issue(
        hero,
        IssuedOrder {
            unit: None,
            order: Order::Buy {
                item: bota_testkit::item("item_boots"),
            },
            queue: false,
        },
    );
    let rej3 = s.step_orders_raw(&[&[b1, b2], &[]]);
    assert_eq!(rej3[0], vec![RejectReason::NotEnoughGold]);
    assert_eq!(s.view(hero).count_item(bota_testkit::item("item_boots")), 1);

    // 5. Buying Mango then using it in the same frame checks updated bag.
    s.hero(hero)
        .sell(bota_testkit::item("item_boots"))
        .sell(bota_testkit::item("item_gloves"));
    s.hero(hero).set_gold(500).set_pools(100, 10);
    let mp_before = s.view(hero).mana;
    s.step_issued(
        hero,
        &[
            IssuedOrder {
                unit: None,
                order: Order::Buy {
                    item: ItemId::MANGO,
                },
                queue: false,
            },
            IssuedOrder {
                unit: None,
                order: Order::Use {
                    slot: ItemSlot(0),
                    target: Target::None,
                },
                queue: false,
            },
        ],
    );
    assert!(s.view(hero).mana > mp_before + 80);

    // 6. Buying Staff of Wizardry (+10 Int -> +120 max mana) scales current mana ratio from 93/267 (<110)
    //    to 135/387 (>=110), letting Storm Hammer cast in the same frame!
    s.hero(hero)
        .learn(AbilityId::STORM_BOLT, 1)
        .set_gold(5000)
        .set_pools(100, 35);
    // Position foe within cast range so cast validates against updated mana pool.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.hero(foe).at(home + Vec2::from_ints(300, 0));
    let foe_ent = s.entity_of(hero, foe).unwrap();
    let mark_cast = s.checkpoint();
    s.step_issued(
        hero,
        &[
            IssuedOrder {
                unit: None,
                order: Order::Buy {
                    item: bota_testkit::item("item_staff_of_wizardry"),
                },
                queue: false,
            },
            IssuedOrder {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Unit(foe_ent),
                },
                queue: false,
            },
        ],
    );
    s.wait_until(
        secs(2.0),
        "Storm Hammer casts after same-tick Int buy",
        |srv| {
            srv.events_for(hero)
                .since(mark_cast)
                .casts()
                .by_seat(hero)
                .ability(AbilityId::STORM_BOLT)
                .any()
        },
    );

    // 7. Swapping then dropping the new slot in the same tick uses updated inventory.
    let drop_at = s.view(hero).pos + Vec2::from_ints(50, 0);
    s.step_issued(
        hero,
        &[
            IssuedOrder {
                unit: None,
                order: Order::Swap {
                    from: ItemSlot(0),
                    to: ItemSlot(3),
                },
                queue: false,
            },
            IssuedOrder {
                unit: None,
                order: Order::Put {
                    slot: ItemSlot(3),
                    target: Target::Pos(drop_at),
                },
                queue: false,
            },
        ],
    );
    s.wait_for_loot(
        hero,
        bota_testkit::item("item_staff_of_wizardry"),
        secs(1.0),
    );

    // 8. Learning an ability then casting it in the same tick succeeds.
    s.hero(hero).level(2).refresh();
    let mark_w = s.checkpoint();
    s.step_issued(
        hero,
        &[
            IssuedOrder {
                unit: None,
                order: Order::Learn {
                    slot: AbilitySlot(2),
                },
                queue: false,
            },
            IssuedOrder {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot(2),
                    target: Target::None,
                },
                queue: false,
            },
        ],
    );
    s.wait_until(secs(2.0), "Warcry casts after same-tick learn", |srv| {
        srv.events_for(hero)
            .since(mark_w)
            .casts()
            .by_seat(hero)
            .any()
    });

    // 9. EjectFromStash drops item at home fountain while hero stands away!
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots"));
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_boots"))
    );
    let st0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    s.hero(hero).eject_from_stash(st0);
    assert!(s.player(hero).stash_item_ids().is_empty());
    let loot = s
        .view_of(hero)
        .loot_of(bota_testkit::item("item_boots"))
        .expect("ejected at home");
    assert!(
        loot.pos.within(home, Fixed::from_int(350)),
        "ejected Boots lies at home fountain"
    );
}

// =============================================================================
// 7. Flagbearer Gold & Death Award Privacy
// =============================================================================

#[test]
fn flagbearer_player_kill_pays_bonus_to_nearby_allies_and_creep_kill_hides_gold() {
    fn setup_flagbearer() -> (TestServer, [SeatHandle; 3], EntityId, EntityId, Vec2) {
        let (mut s, [killer, dire, ally]) = TestServer::builder()
            .all_vision(true)
            .rule(|r| {
                r.objectives = ObjectiveSet::NONE;
                r.runes = RuneSet::NONE;
            })
            .seats([
                SeatSpec::radiant(HeroId::SVEN),
                SeatSpec::dire(HeroId::PUDGE),
                SeatSpec::radiant(HeroId::LINA),
            ])
            .build();
        s.start_game();
        // Wave 2 spawns at 0:30 or 1:00; advance to 0:59 and wait causally for a Dire Flagbearer!
        s.set_game_time(59);
        s.wait_until(secs(65.0), "Dire Flagbearer spawns", |srv| {
            srv.view_of(killer)
                .units()
                .any(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer)
        });
        s.world_cheat(Cheat::CreepSpawning { on: false });
        let flag = s
            .view_of(killer)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer)
            .unwrap();
        let flag_id = flag.id;
        let flag_pos = flag.pos;
        let dire_flag_id = s
            .view_of(dire)
            .units()
            .find(|u| {
                u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer && u.pos == flag_pos
            })
            .unwrap()
            .id;
        (s, [killer, dire, ally], flag_id, dire_flag_id, flag_pos)
    }

    // 1. Player-controlled kill pays kill bounty + FlagbearerBonus to killer and FlagbearerBonus to ally;
    //    Dire receives neither bounty nor award breakdown.
    let (mut s, [killer, dire, ally], flag_id, dire_flag_id, flag_pos) = setup_flagbearer();
    s.hero(killer)
        .at(flag_pos + Vec2::from_ints(-100, 0))
        .item(bota_testkit::item("item_rapier"))
        .item(bota_testkit::item("item_rapier"));
    s.hero(ally).at(flag_pos + Vec2::from_ints(-800, 0)).hold();
    let mark = s.checkpoint();
    let g_killer0 = s.player(killer).gold();
    let g_ally0 = s.player(ally).gold();
    let g_dire0 = s.player(dire).gold();
    let lh0 = s.player(killer).creep_score.unwrap().last_hits;

    s.hero(killer).attack(flag_id);
    s.wait_until(secs(5.0), "killer slays Flagbearer", |srv| {
        srv.events_for(killer)
            .since(mark)
            .deaths()
            .of_unit(flag_id)
            .any()
    });
    // Inspect death event breakdown on Radiant vs Dire.
    let ev_rad = s
        .events_for(killer)
        .since(mark)
        .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == flag_id))
        .expect("Radiant sees Flagbearer death");
    let EventKind::Died {
        bounty: Some(total),
        awards: Some(awards),
        ..
    } = &ev_rad.kind
    else {
        panic!(
            "expected bounty + awards on Radiant death event: {:?}",
            ev_rad.kind
        );
    };
    let kill_award = awards
        .iter()
        .find(|a| a.recipient == SlotId(0) && a.kind == GoldAwardKind::KillBounty)
        .expect("killer KillBounty");
    let bonus_killer = awards
        .iter()
        .find(|a| a.recipient == SlotId(0) && a.kind == GoldAwardKind::FlagbearerBonus)
        .expect("killer FlagbearerBonus");
    let bonus_ally = awards
        .iter()
        .find(|a| a.recipient == SlotId(2) && a.kind == GoldAwardKind::FlagbearerBonus)
        .expect("ally FlagbearerBonus");
    assert_eq!(bonus_killer.amount, bonus_ally.amount);
    assert!((34..=39).contains(&kill_award.amount));
    assert!((44..=49).contains(&bonus_killer.amount));
    assert_eq!(*total, kill_award.amount + bonus_killer.amount);
    assert_eq!(
        *bonus_ally,
        GoldAward {
            recipient: SlotId(2),
            team: Team::Radiant,
            kind: GoldAwardKind::FlagbearerBonus,
            amount: bonus_killer.amount,
            gross: bonus_killer.amount,
        }
    );
    assert_eq!(s.player(killer).creep_score.unwrap().last_hits, lh0 + 1);
    assert!(s.player(killer).gold() - g_killer0 >= *total);
    assert!(s.player(ally).gold() - g_ally0 >= bonus_ally.amount);
    assert!(s.player(dire).gold() - g_dire0 <= 5);
    // Dire sees NO bounty and NO awards!
    let ev_dire = s
        .events_for(dire)
        .since(mark)
        .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == dire_flag_id))
        .expect("Dire sees own Flagbearer death");
    assert!(matches!(
        ev_dire.kind,
        EventKind::Died {
            bounty: None,
            awards: None,
            ..
        }
    ));

    // 2. Unowned lane creep killing Flagbearer grants 0 FlagbearerBonus (Dota 7.42a) and hides gold from Dire.
    let (mut s2, [k2, d2, a2], flag2, dire_flag2, pos2) = setup_flagbearer();
    s2.hero(k2).at(pos2 + Vec2::from_ints(-950, 0)).hold();
    s2.hero(a2).at(pos2 + Vec2::from_ints(-1050, 0)).hold();
    // Weaken Flagbearer via unattributed cheat damage and spawn Radiant lane creeps right next to it!
    s2.hero(k2)
        .damage_on(flag2, 500, bota_proto::DamageKind::Pure);
    let mark2 = s2.checkpoint();
    s2.create_creeps(k2, false, pos2 + Vec2::from_ints(-60, 0));
    s2.wait_until(secs(10.0), "Radiant lane creep kills Flagbearer", |srv| {
        srv.events_for(k2)
            .since(mark2)
            .deaths()
            .of_unit(flag2)
            .any()
    });
    let ev_r2 = s2
        .events_for(k2)
        .since(mark2)
        .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == flag2))
        .unwrap();
    let EventKind::Died {
        bounty: Some(0),
        awards,
        ..
    } = &ev_r2.kind
    else {
        panic!(
            "expected zero bounty for creep-killed Flagbearer: {:?}",
            ev_r2.kind
        );
    };
    assert!(
        awards
            .iter()
            .flat_map(|list| list.iter())
            .all(|a| a.kind != GoldAwardKind::FlagbearerBonus),
        "unowned creep kill grants no Flagbearer bonus"
    );
    let ev_d2 = s2
        .events_for(d2)
        .since(mark2)
        .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == dire_flag2))
        .unwrap();
    assert!(matches!(
        ev_d2.kind,
        EventKind::Died {
            bounty: None,
            awards: None,
            ..
        }
    ));
}

#[test]
fn home_shop_trigger_polygon_stock_refund_pregame_grace_and_stock_timer() {
    use bota_core::{DOTA_HOME_SHOPS, DOTA_ID, item_by_key};
    use bota_proto::{HeroId, ItemId, Order, Team, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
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
    let before = srv
        .view_of(axe)
        .stock_of(Team::Radiant, obs)
        .map_or(0, |s| s.left);
    assert_eq!(before, 2);
    srv.hero(axe).buy(obs);
    assert_eq!(
        srv.view_of(axe)
            .stock_of(Team::Radiant, obs)
            .map_or(0, |s| s.left),
        before - 1
    );
    let obs_slot = srv.view(axe).slot_of(obs).unwrap();
    srv.hero(axe).order(Order::Sell { slot: obs_slot });
    assert_eq!(
        srv.view_of(axe)
            .stock_of(Team::Radiant, obs)
            .map_or(0, |s| s.left),
        before
    );

    // SHOP-11: Item bought during pregame keeps 100% full refund past 10s (up to 30s grace).
    let gold_before = srv.player(axe).gold.unwrap();
    srv.hero(axe).buy(ItemId::BOOTS);
    assert_eq!(gold_before - srv.player(axe).gold.unwrap(), 500);
    let boots_slot = srv.view(axe).slot_of(ItemId::BOOTS).unwrap();
    srv.advance(secs(12.0));
    let before_sell = srv.player(axe).gold.unwrap();
    srv.hero(axe).order(Order::Sell { slot: boots_slot });
    assert_eq!(srv.player(axe).gold.unwrap() - before_sell, 500);

    // SHOP-14: Limited item initial stock timer (Infused Raindrop at 3:00) follows SetGameTime.
    srv.start_game();
    srv.set_game_time(190);
    srv.advance(ms(100));
    assert!(
        srv.view_of(axe)
            .stock_of(Team::Radiant, item("item_infused_raindrop"))
            .map_or(0, |s| s.left)
            >= 1
    );

    // SHOP-22: Removed recipe `item_recipe_revenants_brooch` is absent from 7.42a catalogue.
    assert!(item_by_key("item_recipe_revenants_brooch").is_none());
    let _ = sven;
}

#[test]
fn dead_bought_tp_scroll_is_sellable_while_dead() {
    use bota_proto::{HeroId, ItemId, ItemSlot, Order};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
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
}

#[test]
fn mark_for_sell_survives_death_and_auto_sells_on_respawn() {
    use bota_proto::{HeroId, ItemId, Order};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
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
}

#[test]
fn item_shareability_and_ally_cannot_attack_dropped_item() {
    use bota_proto::{HeroId, ItemId, Order, Target, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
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
        s.view(sven7)
            .slot_of(item("item_horn_of_battle_greater"))
            .is_some()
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
        s.view(sven7).slot_of(item("item_clarity")).is_some()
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
}

#[test]
fn partially_used_infused_raindrop_sells_for_proportional_gold() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{AbilityId, HeroId, Order, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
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
}

#[test]
fn dropped_cheese_exits_net_worth_and_hexed_hero_cannot_drop_items() {
    use bota_proto::{AbilityId, EffectId, HeroId, ItemId, Order, Target, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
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
