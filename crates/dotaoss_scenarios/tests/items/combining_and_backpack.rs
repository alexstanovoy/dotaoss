//! E2E tests for Item Combining, Disassembly, Backpack Grace, Slot/Ability Charges,
//! and Shared Cooldowns.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_core::{Catalogue, DOTA_ID, DisassembleRule, ITEMS, NeutralKind, item_def, map_of};
use dotaoss_proto::{
    AbilityId, Attribute, Disassembly, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RejectReason, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    item, offset,
};

fn fountain_shop() -> (TestServer, SeatHandle, SeatHandle, Vec2, UnitHandle) {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero).set_gold(50_000);
    (s, hero, foe, home, cour)
}

fn disassembly_fountain() -> (TestServer, [SeatHandle; 3], Vec2, UnitHandle) {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .fixed_respawn(20.s())
        .seats([
            Seat::rad(HeroId::SVEN).gold(50_000),
            Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
            Seat::rad(HeroId::LINA).gold(50_000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    (s, [hero, foe, ally], home, cour)
}

fn sell_all_bag(s: &mut TestServer, hero: SeatHandle) {
    for i in 0..9u8 {
        if s.view(hero)
            .item_in(ItemSlot::new(i).expect("slot"))
            .is_some()
        {
            s.hero(hero).sell_slot(ItemSlot::new(i).expect("slot"));
        }
    }
}

// =============================================================================
// 1. Combining
// =============================================================================

#[test]
fn combining_in_stash_across_shop_and_on_courier_delivery() {
    let (mut s, hero, _, home, cour) = fountain_shop();

    // Parts bought away build in stash (Power Treads = Boots + Gloves + Belt).
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_boots")
        .buy("item_gloves")
        .buy(ItemId::BELT);
    assert_eq!(
        s.player(hero).stash_item_ids(),
        vec![item("item_power_treads")]
    );
    s.hero(hero).sell("item_power_treads");

    // Stash and hero build together at shop, NOT afar.
    s.hero(hero).at(home).buy("item_boots");
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_gloves")
        .buy(ItemId::BELT);
    assert!(s.view(hero).has_item("item_boots"));
    assert!(!s.view(hero).has_item("item_power_treads"));
    assert!(
        !s.player(hero)
            .stash_item_ids()
            .contains(&item("item_power_treads"))
    );
    s.hero(hero).at(home);
    s.wait_for_item(hero, "item_power_treads", 1.s());
    assert!(s.player(hero).stash_item_ids().is_empty());
    s.hero(hero).sell("item_power_treads");

    // Parts on courier build on courier; delivery builds with hero's held parts.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_boots")
        .buy("item_gloves");
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier holds Boots + Gloves", |s| {
        s.unit_view(cour).has_item("item_boots") && s.unit_view(cour).has_item("item_gloves")
    });
    s.hero(hero).buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "parts build on courier", |s| {
        s.unit_view(cour).has_item("item_power_treads")
    });
    s.unit(cour).sell("item_power_treads");

    s.hero(hero).at(home).buy("item_boots");
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_gloves")
        .buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier took Gloves+Belt", |s| {
        s.unit_view(cour).has_item("item_gloves")
    });
    s.unit(cour).at(arena_east(-120));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, "item_power_treads", 5.s());
    assert!(!s.view(hero).has_item("item_boots"));

    // Composite purchase credits parts held on courier and in stash.
    s.hero(hero).at(home).sell("item_power_treads");
    s.unit(cour).at(home);
    s.hero(hero).at(ARENA_WEST).buy("item_boots");
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier holds Boots", |s| {
        s.unit_view(cour).has_item("item_boots")
    });
    s.hero(hero).buy("item_gloves");
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    // Gloves (450) is all that is still missing; passive income pays at most one gold in the tick the purchase takes.
    assert!((449..=450).contains(&(g0 - s.player(hero).gold())));
}

#[test]
fn minimal_catalogue_rejects_uncatalogued_composite_build() {
    let minimal = Catalogue::first(20).expect("valid catalogue");
    let (mut s, [hero, _]) = TestServer::builder()
        .catalogue(minimal)
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            Seat::rad(HeroId::SVEN).gold(10_000),
            Seat::dire(HeroId::PUDGE),
        ])
        .build();
    s.start_game();
    assert!(
        s.server_admission(
            hero,
            None,
            Order::Buy {
                item: item("item_power_treads"),
            },
            dotaoss_proto::QueueMode::Now,
        )
        .is_err()
    );
}

#[test]
fn combining_preserves_oldest_purchase_longest_waits_and_unused_refunds_full_within_10s() {
    let (mut s, hero, _, _, _) = fountain_shop();
    s.hero(hero).buy("item_power_treads");
    assert_eq!(
        s.view(hero)
            .try_item("item_power_treads")
            .unwrap()
            .sell_price(),
        Some(1400)
    );
    s.hero(hero).sell("item_power_treads");

    // Oldest component timestamp preserved -> half price when Boots is >10s old.
    s.hero(hero).buy("item_boots");
    s.advance(11.s());
    s.hero(hero).buy("item_gloves").buy(ItemId::BELT);
    assert!(s.view(hero).has_item("item_power_treads"));
    assert_eq!(
        s.view(hero)
            .try_item("item_power_treads")
            .unwrap()
            .sell_price(),
        Some(700)
    );
    s.hero(hero).sell("item_power_treads");

    // Longest cooldown preserved across upgrade (Blink -> Arcane Blink).
    let (mut s2, h2, _, home, _) = fountain_shop();
    s2.hero(h2).buy(ItemId::BLINK_DAGGER);
    s2.hero(h2)
        .use_item_on(ItemId::BLINK_DAGGER, offset(home, 150, 0))
        .until_cast();
    assert!(s2.view(h2).item_cooldown(ItemId::BLINK_DAGGER) > 12.s());
    let sec = s2.secret_shop_pos(Team::Radiant);
    s2.hero(h2)
        .at(home)
        .buy("item_recipe_arcane_blink")
        .at(sec)
        .buy("item_mystic_staff");
    assert!(s2.view(h2).has_item("item_arcane_blink"));
    assert!(s2.view(h2).item_cooldown("item_arcane_blink") > 10.s());
}

// =============================================================================
// 2. Disassembly & Combine Locking
// =============================================================================

#[test]
fn disassembly_locks_parts_hides_from_enemy_expires_and_ends_on_use() {
    let (mut s, [hero, foe, _], _, _) = disassembly_fountain();

    s.hero(hero).buy("item_power_treads");
    assert!(matches!(
        s.view(hero).try_item("item_power_treads").unwrap().disassembly(),
        Some(Disassembly::Window { ticks_left }) if !ticks_left.is_zero()
    ));
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .try_item("item_power_treads")
            .unwrap()
            .disassembly(),
        None
    );

    s.hero(hero).disassemble("item_power_treads");
    for part in ["item_boots", "item_gloves", "item_belt_of_strength"] {
        assert_eq!(s.view(hero).try_item(part).unwrap().locked(), Some(true));
        assert_eq!(
            s.view_of(foe)
                .seat_hero(hero)
                .unwrap()
                .try_item(part)
                .unwrap()
                .locked(),
            None
        );
    }
    let g0 = s.player(hero).gold();
    s.hero(hero).sell("item_gloves");
    assert!(s.player(hero).gold() - g0 >= 450);
    s.hero(hero).sell("item_boots").sell(ItemId::BELT);

    // 10s window expires; using a build ends window immediately.
    s.hero(hero).buy("item_power_treads");
    s.advance(10.5.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_power_treads")
            .unwrap()
            .disassembly(),
        None
    );
    let pt_slot = s.view(hero).slot_of("item_power_treads").unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot: pt_slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(hero).sell("item_power_treads");

    s.hero(hero).buy("item_phase_boots");
    assert!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .disassembly()
            .is_some()
    );
    s.hero(hero).use_item("item_phase_boots").until_cast();
    assert_eq!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .disassembly(),
        None
    );
}

#[test]
fn disassembly_rules_perseverance_always_midas_never_and_clears_mute() {
    let (mut s, [hero, _, _], home, _) = disassembly_fountain();
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(hero)
        .at(sec)
        .buy(ItemId::PERSEVERANCE)
        .at(home)
        .buy("item_hand_of_midas")
        .buy(ItemId::IRON_BRANCH);
    for it in ["item_hand_of_midas", "item_branches"] {
        let slot = s.view(hero).slot_of(it).unwrap();
        s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .expect_rejected(RejectReason::NotDisassemblable);
    }
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::PERSEVERANCE)
            .unwrap()
            .disassembly(),
        Some(Disassembly::Always)
    );
    s.hero(hero).disassemble(ItemId::PERSEVERANCE);
    assert!(
        s.view(hero).has_item("item_ring_of_health") && s.view(hero).has_item("item_void_stone")
    );
    sell_all_bag(&mut s, hero);

    // Disassembly clears cooldown and mute on every component (Echo Sabre).
    s.hero(hero)
        .at(sec)
        .buy("item_void_stone")
        .at(home)
        .buy("item_echo_sabre")
        .at(ARENA_WEST)
        .backpack("item_echo_sabre", 0)
        .unbackpack("item_echo_sabre", 0)
        .backpack("item_echo_sabre", 0)
        .unbackpack("item_echo_sabre", 0);
    assert!(s.view(hero).item_mute("item_echo_sabre") > 4.s());
    s.hero(hero).disassemble("item_echo_sabre");
    for part in ["item_ogre_axe", "item_broadsword", "item_void_stone"] {
        assert!(s.view(hero).has_item(part));
        assert_eq!(s.view(hero).item_mute(part), Duration::ZERO);
    }

    // Static disassembly rule check across shipped Dota 7.42a data.
    assert_eq!(
        item_def(ItemId::PERSEVERANCE).unwrap().disassemble,
        DisassembleRule::Always
    );
    assert_eq!(
        item_def(item("item_hand_of_midas")).unwrap().disassemble,
        DisassembleRule::Never
    );
    assert_eq!(
        item_def(item("item_power_treads")).unwrap().disassemble,
        DisassembleRule::Window
    );
    assert!(!ITEMS.is_empty());
}

#[test]
fn disassembly_in_backpack_courier_stash_and_ground_overflow() {
    let (mut s, [hero, _, _], home, cour) = disassembly_fountain();

    // In backpack.
    s.hero(hero)
        .buy("item_power_treads")
        .backpack("item_power_treads", 0)
        .disassemble("item_power_treads");
    assert_eq!(
        s.view(hero).slot_of("item_boots"),
        Some(ItemSlot::of::<6>())
    );
    sell_all_bag(&mut s, hero);

    // On courier.
    s.hero(hero)
        .buy("item_power_treads")
        .put_item("item_power_treads", cour);
    s.wait_until(2.s(), "courier holds Treads", |s| {
        s.unit_view(cour).has_item("item_power_treads")
    });
    s.unit(cour).disassemble("item_power_treads");
    assert!(s.unit_view(cour).has_item("item_boots"));
    for it in ["item_boots", "item_gloves", "item_belt_of_strength"] {
        s.unit(cour).sell(it);
    }

    // In stash (rejected when away, allowed at shop).
    s.hero(hero).at(ARENA_WEST).buy("item_power_treads");
    let st_pt = s.player(hero).stash_slot_of("item_power_treads").unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot: st_pt })
        .expect_rejected(RejectReason::NotAtShop);
    s.hero(hero).at(home).disassemble_slot(st_pt);
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&item("item_boots"))
    );
    for it in ["item_boots", "item_gloves", "item_belt_of_strength"] {
        s.hero(hero).sell(it);
    }

    // Overflow drops onto ground when bag has 8 other items + Power Treads.
    for _ in 0..8 {
        s.hero(hero).buy(ItemId::IRON_BRANCH);
    }
    s.hero(hero)
        .buy("item_power_treads")
        .disassemble("item_power_treads");
    assert!(
        s.view_of(hero).loot_of("item_gloves").is_some()
            || s.view_of(hero).loot_of(ItemId::BELT).is_some()
    );
}

#[test]
fn disassembly_foreign_carrier_rejection_and_death_window_behavior() {
    let (mut s, [hero, foe, ally], _, _) = disassembly_fountain();

    s.hero(hero)
        .buy("item_power_treads")
        .put_item("item_power_treads", ally);
    s.wait_for_item(ally, "item_power_treads", 3.s());
    let a_pt = s.view(ally).slot_of("item_power_treads").unwrap();
    s.hero(ally)
        .try_order(Order::Disassemble { slot: a_pt })
        .expect_rejected(RejectReason::NotYourItem);
    s.hero(ally)
        .try_order(Order::SetCombineLock {
            slot: a_pt,
            locked: true,
        })
        .expect_rejected(RejectReason::NotYourItem);

    // Returning to owner does not restore disassembly window.
    s.hero(ally).put_item("item_power_treads", hero);
    s.wait_for_item(hero, "item_power_treads", 3.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_power_treads")
            .unwrap()
            .disassembly(),
        None
    );

    // Carrier death ends carried window while stash keeps its window.
    s.hero(hero)
        .sell("item_power_treads")
        .buy("item_power_treads");
    s.hero(hero).at(ARENA_WEST).buy("item_power_treads");
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());
    s.hero(hero).respawn();
    s.wait_for_respawn(hero, 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_power_treads")
            .unwrap()
            .disassembly(),
        None
    );
    assert!(
        s.player(hero)
            .stash_slot(0)
            .unwrap()
            .disassembly()
            .is_some()
    );
}

#[test]
fn disassembly_transfers_wand_charges_and_treads_attribute_part() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            Seat::rad(HeroId::SVEN).gold(50_000),
            Seat::dire(HeroId::LINA)
                .learn(AbilityId::DRAGON_SLAVE, 1)
                .at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);

    s.hero(hero).buy("item_magic_wand");
    s.hero(foe).at(offset(home, 400, 0)).invulnerable(true);
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, home)
        .until_cast();
    assert_eq!(s.view(hero).item_charges("item_magic_wand"), 1);
    s.hero(hero).disassemble("item_magic_wand");
    assert_eq!(s.view(hero).item_charges("item_magic_stick"), 1);
    sell_all_bag(&mut s, hero);

    // Int Power Treads built from Robe disassembles back into Robe.
    s.hero(hero)
        .buy("item_boots")
        .buy("item_gloves")
        .buy("item_robe");
    assert_eq!(
        s.view(hero).try_item("item_power_treads").unwrap().mode,
        Some(Attribute::Intelligence)
    );
    s.hero(hero).disassemble("item_power_treads");
    assert!(s.view(hero).has_item("item_robe"));
}

#[test]
fn combine_lock_blocks_assembly_keeps_consumable_merge_and_movement() {
    let (mut s, hero, _, home, cour) = fountain_shop();

    s.hero(hero)
        .buy("item_boots")
        .set_combine_lock("item_boots", true)
        .set_combine_lock("item_boots", true);
    assert_eq!(
        s.view(hero).try_item("item_boots").unwrap().locked(),
        Some(true)
    );
    s.hero(hero).buy("item_gloves").buy(ItemId::BELT);
    assert!(!s.view(hero).has_item("item_power_treads"));

    // Composite buy credits unlocked Gloves+Belt, not locked Boots (pays 500g).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    // Boots (500) is all that is still missing; passive income pays at most one gold in the tick the purchase takes.
    assert!((499..=500).contains(&(g0 - s.player(hero).gold())));
    assert!(s.view(hero).has_item("item_boots") && s.view(hero).has_item("item_power_treads"));
    s.hero(hero).sell("item_power_treads");

    // Courier delivery respects locked Boots; unlocking immediately assembles.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy("item_gloves")
        .buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier holds Gloves+Belt", |s| {
        s.unit_view(cour).has_item("item_gloves")
    });
    s.unit(cour).at(arena_east(-100));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, "item_gloves", 4.s());
    assert!(!s.view(hero).has_item("item_power_treads"));
    s.hero(hero).set_combine_lock("item_boots", false);
    assert!(s.view(hero).has_item("item_power_treads"));

    // Locked Tango & Mango keep merging same-item charges on buy.
    s.hero(hero)
        .at(home)
        .buy("item_tango")
        .buy(ItemId::MANGO)
        .set_combine_lock("item_tango", true)
        .set_combine_lock(ItemId::MANGO, true)
        .buy("item_tango")
        .buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_charges("item_tango"), 6);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);

    // Locking does not interrupt an ongoing Move order.
    let dest = offset(home, 800, 800);
    s.hero(hero).move_to(dest);
    s.advance(150.ms());
    let pos_mid = s.view(hero).pos;
    s.hero(hero).set_combine_lock("item_tango", false);
    s.advance(300.ms());
    assert!(s.view(hero).pos.distance_squared(dest) < pos_mid.distance_squared(dest));
}

// =============================================================================
// 3. Backpack Grace (5s First-Entry Rule, Shops, History, Merging, Prediction)
// =============================================================================

#[test]
fn backpack_first_entry_grace_exhaustion_second_visit_shops_and_privacy() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(20_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::LINA).east(80).gold(20_000),
    ])
    .build();
    s.start_game();
    let (home, dire_f, sec) = (
        s.fountain_pos(Team::Radiant),
        s.fountain_pos(Team::Dire),
        s.secret_shop_pos(Team::Radiant),
    );
    s.hero(hero).invulnerable(true);
    for unit in [hero, ally] {
        s.hero(unit)
            .items(&[ItemId::IRON_BRANCH; dotaoss_proto::INVENTORY_SLOTS]);
    }

    // New to the hero and with no room in the inventory, an item leaves the backpack it lands in
    // without downtime within 5s; backpack view is own-side only.
    s.hero(hero).item("item_boots");
    assert!(s.player(hero).backpack_grace_left(0) > 4.5.s());
    assert!(
        s.view_of(foe)
            .seat_player(hero)
            .unwrap()
            .backpack()
            .is_none()
    );
    s.advance(3.s());
    s.hero(hero).unbackpack("item_boots", 0);
    assert_eq!(s.view(hero).item_mute("item_boots"), Duration::ZERO);

    // Put away by hand -> 6s mute; home/secret/enemy base shops clear mute.
    for shop_pos in [home, sec, offset(dire_f, -250, -250)] {
        s.hero(hero)
            .at(ARENA_WEST)
            .backpack("item_boots", 0)
            .unbackpack("item_boots", 0);
        assert!(s.view(hero).item_mute("item_boots") > 5.s());
        s.hero(hero).at(shop_pos);
        s.advance(100.ms());
        assert_eq!(s.view(hero).item_mute("item_boots"), Duration::ZERO);
    }

    // 5s in backpack exhausts grace; drop/retrieve doesn't renew, another hero gets fresh grace.
    // Iron Branch took the backpack's first slot from the boots.
    s.hero(hero).at(ARENA_WEST).item("item_gloves");
    assert!(s.player(hero).backpack_grace_left(1) > 4.5.s());
    s.advance(5.2.s());
    assert_eq!(s.player(hero).backpack_grace_left(1), Duration::ZERO);
    s.hero(hero).unbackpack("item_gloves", 1);
    assert!(s.view(hero).item_mute("item_gloves") > 5.5.s());

    s.wait_for_item_unmuted(hero, "item_gloves", 6.5.s());
    s.hero(hero).drop_item("item_gloves", arena_east(40));
    let gl_loot = s.wait_for_loot(hero, "item_gloves", 1.s());
    s.hero(hero).take(gl_loot);
    s.wait_for_item(hero, "item_gloves", 1.s());
    s.hero(hero)
        .backpack("item_gloves", 0)
        .unbackpack("item_gloves", 1);
    assert!(s.view(hero).item_mute("item_gloves") > 5.s());

    s.wait_for_item_unmuted(hero, "item_gloves", 6.5.s());
    s.hero(hero).put_item("item_gloves", ally);
    s.wait_for_item(ally, "item_gloves", 2.s());
    s.hero(ally).unbackpack("item_gloves", 0);
    assert_eq!(s.view(ally).item_mute("item_gloves"), Duration::ZERO);

    // Put away by the hero that had it at hand, it has none.
    s.hero(ally)
        .backpack("item_gloves", 0)
        .unbackpack("item_gloves", 0);
    assert!(s.view(ally).item_mute("item_gloves") > 5.5.s());
}

#[test]
fn backpack_grace_history_persists_across_assembly_and_disassembly() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::rad(HeroId::LINA).east(80).gold(50_000),
    ])
    .build();
    s.start_game();
    s.hero(hero).item("item_boots").backpack("item_boots", 0);
    s.advance(5.2.s());
    s.hero(hero).unbackpack("item_boots", 0);
    s.wait_for_item_unmuted(hero, "item_boots", 6.5.s());

    s.hero(hero).item("item_gloves").item(ItemId::BELT);
    assert!(s.view(hero).has_item("item_power_treads"));
    s.hero(hero)
        .backpack("item_power_treads", 0)
        .unbackpack("item_power_treads", 0);
    assert!(s.view(hero).item_mute("item_power_treads") > 5.s());

    s.hero(hero).disassemble("item_power_treads");
    s.hero(hero)
        .backpack(ItemId::BELT, 0)
        .unbackpack(ItemId::BELT, 2);
    assert!(s.view(hero).item_mute(ItemId::BELT) > 5.s());
}

#[test]
fn backpack_build_has_no_grace_even_of_parts_that_have_it() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    s.hero(hero)
        .items(&[ItemId::IRON_BRANCH; dotaoss_proto::INVENTORY_SLOTS])
        .item("item_boots");
    s.advance(500.ms());
    s.hero(hero).item("item_gloves");
    assert!(s.player(hero).backpack_grace_left(0) > 4.s());
    assert!(s.player(hero).backpack_grace_left(1) > 4.5.s());
    s.hero(hero).item(ItemId::BELT);
    let treads = usize::from(s.view(hero).slot_of("item_power_treads").unwrap().index());
    let at = treads
        .checked_sub(dotaoss_proto::INVENTORY_SLOTS)
        .expect("Power Treads of parts in the backpack are built in the backpack");
    assert_eq!(s.player(hero).backpack_grace_left(at), Duration::ZERO);
}

#[test]
fn backpack_ward_dispenser_grace_exhaustion_and_stack_merge() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    s.hero(hero)
        .item(ItemId::OBSERVER_WARD)
        .backpack(ItemId::OBSERVER_WARD, 0);
    s.advance(5.2.s());
    s.hero(hero).unbackpack(ItemId::OBSERVER_WARD, 0);
    s.wait_for_item_unmuted(hero, ItemId::OBSERVER_WARD, 6.5.s());
    s.hero(hero).item(ItemId::SENTRY_WARD);
    assert!(s.view(hero).has_item("item_ward_dispenser"));
    s.hero(hero)
        .backpack("item_ward_dispenser", 0)
        .unbackpack("item_ward_dispenser", 0);
    assert!(s.view(hero).item_mute("item_ward_dispenser") > 5.s());

    // Fresh resident Observer in backpack keeps its grace when another merges into it.
    let (mut s2, [h2, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s2.start_game();
    s2.hero(h2)
        .items(&[ItemId::IRON_BRANCH; dotaoss_proto::INVENTORY_SLOTS])
        .item(ItemId::OBSERVER_WARD);
    s2.advance(1.s());
    let rem0 = s2.player(h2).backpack_grace_left(0);
    s2.hero(h2).item(ItemId::OBSERVER_WARD);
    let rem1 = s2.player(h2).backpack_grace_left(0);
    assert!(rem1 > 2.s() && rem1 <= rem0 + 100.ms());
}

#[test]
fn backpack_failed_give_and_delayed_dispenser_swap_preserve_grace() {
    let (mut s, [hero, ally]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::rad(HeroId::LINA).east(80)]).build();
    s.start_game();
    for _ in 0..9 {
        s.hero(ally).item(ItemId::IRON_BRANCH);
    }
    s.hero(hero)
        .items(&[ItemId::IRON_BRANCH; dotaoss_proto::INVENTORY_SLOTS])
        .item("item_boots");
    s.advance(2.s());
    let g0 = s.player(hero).backpack_grace_left(0);
    s.hero(hero).put_item("item_boots", ally);
    s.advance(200.ms());
    let g1 = s.player(hero).backpack_grace_left(0);
    assert!(g1 > 1.s() && g1 <= g0);

    // Delayed order-prediction swap of Dispenser out of backpack matches server mute.
    let (mut s2, [h2, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(10_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .order_delay(0, 100.ms())
    .build();
    s2.start_game();
    s2.hero(h2).item(ItemId::OBSERVER_WARD).item("item_boots");
    s2.advance(300.ms());
    s2.hero(h2).backpack(ItemId::OBSERVER_WARD, 0);
    s2.advance(5.5.s());
    s2.hero(h2).item(ItemId::SENTRY_WARD);
    s2.advance(300.ms());
    let disp_slot = s2.view(h2).slot_of("item_ward_dispenser").unwrap();
    if disp_slot.index() >= dotaoss_proto::INVENTORY_SLOTS as u8 {
        s2.hero(h2).move_item(disp_slot, ItemSlot::of::<1>());
        s2.advance(300.ms());
        assert!(s2.view(h2).item_mute("item_ward_dispenser") > 4.s());
    }
}

// =============================================================================
// 4. Shared Cooldowns & Slot / Ability Charges
// =============================================================================

#[test]
fn shared_cooldowns_ghost_scepter_stick_wand_and_spirit_bear_rate() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(6).gold(50_000),
        Seat::dire(HeroId::LINA)
            .at(ARENA_EAST)
            .learn(AbilityId::DRAGON_SLAVE, 1),
    ])
    .build();
    s.start_game();

    // Two Ghost Scepters share one cooldown.
    s.hero(hero)
        .items(&[ItemId::GHOST_SCEPTER, ItemId::GHOST_SCEPTER])
        .use_slot_on(ItemSlot::of::<0>(), Target::None);
    let cd0 = s.ticks_to_dur(
        s.view(hero)
            .item_in(ItemSlot::of::<0>())
            .unwrap()
            .cooldown_left(),
    );
    let cd1 = s.ticks_to_dur(
        s.view(hero)
            .item_in(ItemSlot::of::<1>())
            .unwrap()
            .cooldown_left(),
    );
    assert!(cd0 > Duration::ZERO && cd0 == cd1);

    // Magic Stick and Magic Wand share one cooldown.
    s.hero(hero)
        .item("item_magic_stick")
        .item("item_magic_wand");
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    let wand_slot = s.view(hero).slot_of("item_magic_wand").unwrap();
    let stick_slot = s.view(hero).slot_of("item_magic_stick").unwrap();
    // The enemy's cast charges the first of them alone.
    s.hero(hero).use_slot_on(stick_slot, Target::None);
    assert!(
        s.ticks_to_dur(s.view(hero).item_in(wand_slot).unwrap().cooldown_left()) > Duration::ZERO
    );
    assert!(
        s.ticks_to_dur(s.view(hero).item_in(stick_slot).unwrap().cooldown_left()) > Duration::ZERO
    );

    // Spirit Bear active inventory ticks cooldowns at full 1.0x rate.
    s.hero(hero).cast(AbilityId::SPIRIT_BEAR).until_completed();
    let bear = s.require_unit(hero, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SPIRIT_BEAR))
    });
    let bear_pos = s.unit_view(bear).pos;
    s.hero(hero)
        .at(offset(bear_pos, -60, 0))
        .item(ItemId::BLINK_DAGGER)
        .put_item(ItemId::BLINK_DAGGER, bear);
    s.wait_until(2.s(), "Spirit Bear holds Blink", |s| {
        s.unit_view(bear).has_item(ItemId::BLINK_DAGGER)
    });
    s.unit(bear)
        .use_item_on(ItemId::BLINK_DAGGER, offset(bear_pos, 200, 0))
        .until_cast();
    let b_cd0 = s.unit_view(bear).item_cooldown(ItemId::BLINK_DAGGER);
    s.advance(4.s());
    let dropped = b_cd0.saturating_sub(s.unit_view(bear).item_cooldown(ItemId::BLINK_DAGGER));
    assert!((3.8.s()..=4.3.s()).contains(&dropped));
}

#[test]
fn refresher_orb_and_shard_shared_cooldown_pauses_on_ground() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .items(["item_refresher", "item_refresher_shard", "item_blink"])
            .refresh(),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s.hero(hero)
        .drop_item("item_refresher_shard", arena_east(50));
    let shard_loot = s.wait_for_loot(hero, "item_refresher_shard", 1.s());
    s.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    let pos = s.view(hero).pos;
    s.hero(hero)
        .drop_item(ItemId::BLINK_DAGGER, offset(pos, 0, 40));
    let blink_loot = s.wait_for_loot(hero, ItemId::BLINK_DAGGER, 1.s());
    s.hero(hero).use_item("item_refresher").until_cast();
    assert!(s.view(hero).item_cooldown("item_refresher") > 175.s());

    s.hero(hero)
        .drop_item("item_refresher", offset(pos, -40, 0));
    let orb_loot = s.wait_for_loot(hero, "item_refresher", 1.s());
    s.advance(4.s());
    for (loot, key) in [
        (blink_loot, "item_blink"),
        (orb_loot, "item_refresher"),
        (shard_loot, "item_refresher_shard"),
    ] {
        s.hero(hero).take(loot);
        s.wait_for_item(hero, key, 2.s());
    }
    let blink_cd = s.view(hero).item_cooldown(ItemId::BLINK_DAGGER);
    assert!(blink_cd > 11.s() && blink_cd < 13.5.s());
    assert!(s.view(hero).item_cooldown("item_refresher") > 176.s());
    assert!(s.view(hero).item_cooldown("item_refresher_shard") > 170.s());
}

#[test]
fn midas_dual_charges_backpack_half_rate_and_refresher_rules() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).items([
            "item_hand_of_midas",
            "item_hand_of_midas",
            "item_refresher",
        ]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    let creep1 = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, arena_east(150));
    let creep2 = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, arena_east(200));
    s.hero(hero).use_slot_on(ItemSlot::of::<0>(), creep1);
    s.wait_until(2.s(), "first Hand of Midas fires", |s| {
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges == Some(0)
    });
    // Refresher Orb must not refill Hand of Midas charges.
    s.hero(hero).use_item("item_refresher").until_cast();
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(0)
    );

    s.hero(hero).use_slot_on(ItemSlot::of::<1>(), creep2);
    s.wait_until(2.s(), "second Hand of Midas fires", |s| {
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges == Some(0)
    });
    s.hero(hero)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    let cd_bp0 = s.ticks_to_dur(
        s.view(hero)
            .item_in(ItemSlot::of::<6>())
            .unwrap()
            .cooldown_left(),
    );
    let cd_bag0 = s.ticks_to_dur(
        s.view(hero)
            .item_in(ItemSlot::of::<1>())
            .unwrap()
            .cooldown_left(),
    );
    s.advance(10.s());
    let bp_elapsed = cd_bp0.saturating_sub(
        s.ticks_to_dur(
            s.view(hero)
                .item_in(ItemSlot::of::<6>())
                .unwrap()
                .cooldown_left(),
        ),
    );
    let bag_elapsed = cd_bag0.saturating_sub(
        s.ticks_to_dur(
            s.view(hero)
                .item_in(ItemSlot::of::<1>())
                .unwrap()
                .cooldown_left(),
        ),
    );
    // The backpack runs a cooldown at half rate, on whole ticks.
    assert_eq!(bp_elapsed * 2, bag_elapsed);

    // Cheat::Refresh refills Midas.
    s.hero(hero).refresh();
    assert!(
        s.view(hero)
            .item_in(ItemSlot::of::<1>())
            .unwrap()
            .charges
            .unwrap()
            >= 1
    );
}

#[test]
fn holy_locket_preserves_recharge_across_backpack_swap() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_holy_locket", "item_consecrated_wraps"]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s.advance(5.s());
    s.hero(hero)
        .backpack("item_holy_locket", 0)
        .unbackpack("item_holy_locket", 0);
    s.advance(5.5.s());
    assert!(s.view(hero).item_charges("item_holy_locket") >= 1);
}

#[test]
fn shrapnel_ability_charges_and_enemy_privacy() {
    let (mut s, [sniper, dire]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .learn(AbilityId::SHRAPNEL, 1),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    assert_eq!(s.view(sniper).ability(AbilityId::SHRAPNEL).charges(), 3);
    assert_eq!(
        s.view_of(dire)
            .seat_hero(sniper)
            .unwrap()
            .ability(AbilityId::SHRAPNEL)
            .charges(),
        0
    );
    s.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, ARENA_EAST)
        .until_cast();
    let shrap = s.view(sniper).ability(AbilityId::SHRAPNEL);
    assert_eq!(shrap.charges(), 2);
    assert!(!shrap.charge_restore_left().is_zero());
}

#[test]
fn scepter_pounce_drops_charge_pool_and_demonic_cleanse_preserves_purge_charges() {
    let (mut s, [slark, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(6)
            .learn(AbilityId::POUNCE, 1)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    assert_eq!(s.view(slark).ability(AbilityId::POUNCE).charges(), 2);
    s.hero(slark)
        .drop_item("item_ultimate_scepter", arena_east(50));
    s.wait_for_item_gone(slark, "item_ultimate_scepter", 1.s());
    assert_eq!(s.view(slark).ability(AbilityId::POUNCE).charges(), 0);

    let (mut s2, [sd, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(6)
            .learn(AbilityId::DEMONIC_PURGE, 1)
            .scepter()
            .shard(),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    assert_eq!(s2.view(sd).ability(AbilityId::DEMONIC_PURGE).charges(), 2);
    s2.hero(sd)
        .cast_on(AbilityId::DEMONIC_CLEANSE, sd)
        .until_cast();
    assert_eq!(s2.view(sd).ability(AbilityId::DEMONIC_PURGE).charges(), 2);
    s2.expect_cooldown(sd, AbilityId::DEMONIC_CLEANSE);
}

// =============================================================================
// 5. Targeted Regressions (Full-Slots Combine, Stash Midas, Mute Clear, Locked Ward)
// =============================================================================

#[test]
fn buying_completing_recipe_with_15_full_slots_auto_combines() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE)
                .gold(5000)
                .items(["item_gauntlets", "item_circlet"]),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    for _ in 0..13 {
        s.hero(axe).item(ItemId::IRON_BRANCH);
    }
    assert!(s.view(axe).items.iter().all(Option::is_some));
    assert!(s.player(axe).stash().unwrap().iter().all(Option::is_some));
    s.hero(axe).buy("item_recipe_bracer");
    assert!(s.view(axe).has_item(ItemId::BRACER));
}

#[test]
fn midas_charge_restore_ticks_at_half_rate_in_stash() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).item(ItemId::HAND_OF_MIDAS),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    s.start_game();
    s.set_game_time(65);
    s.spawn_neutrals();
    let camp_pos = map_of(DOTA_ID).camps[0].pos;
    let home = s.view(axe).pos;
    s.hero(axe).at(offset(camp_pos, 200, 0));
    s.advance(100.ms());
    let creep = s.require_unit(axe, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(600))
    });
    s.hero(axe).use_item_on(ItemId::HAND_OF_MIDAS, creep);
    s.wait_until(1.s(), "Midas consumes a charge", |s| {
        s.view(axe).item_charges(ItemId::HAND_OF_MIDAS) == 1
    });
    s.hero(axe).at(home);
    let midas_slot = s.view(axe).slot_of(ItemId::HAND_OF_MIDAS).unwrap();
    s.hero(axe).move_item(midas_slot, ItemSlot::of::<9>());
    assert_eq!(s.player(axe).stash_slot(0).unwrap().charges, Some(1));
    s.advance(130.s());
    assert_eq!(s.player(axe).stash_slot(0).unwrap().charges, Some(1));
    s.advance(100.s());
    assert_eq!(s.player(axe).stash_slot(0).unwrap().charges, Some(2));
}

#[test]
fn disassembling_backpack_muted_item_clears_component_mute() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_vanguard"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(axe).backpack("item_vanguard", 0);
    s.advance(6.s());
    s.hero(axe).unbackpack("item_vanguard", 0);
    assert!(s.view(axe).item_mute("item_vanguard") > 3.s());
    s.hero(axe).disassemble("item_vanguard");
    assert!(
        s.view(axe)
            .items
            .iter()
            .flatten()
            .all(|i| s.ticks_to_dur(i.mute_left()) == Duration::ZERO)
    );
}

#[test]
fn combine_locked_observer_ward_does_not_auto_merge_into_dispenser() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).gold(500).item(ItemId::OBSERVER_WARD),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let o_slot = s.view(axe).slot_of(ItemId::OBSERVER_WARD).unwrap();
    s.hero(axe)
        .try_order(Order::SetCombineLock {
            slot: o_slot,
            locked: true,
        })
        .expect_accepted();
    s.hero(axe).buy(ItemId::SENTRY_WARD);
    assert!(!s.view(axe).has_item("item_ward_dispenser"));
}

#[test]
fn inventory_stack_merging_backpack_6s_mute_grace_and_stash_roundtrip() {
    use dotaoss_proto::HERO_ITEM_SLOTS;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemSlot;
    use dotaoss_proto::Order;
    use dotaoss_proto::RejectReason;
    use dotaoss_proto::Team;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::item;
    use dotaoss_testkit::offset;
    use std::time::Duration;

    let (mut s, [hero]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).gold(5000)]).build();
    let shop = offset(s.fountain_pos(Team::Radiant), 150, 150);
    s.hero(hero).at(shop);

    // 1. First-entry grace avoids 6s mute; away from shop after grace, 6s mute applies and expires.
    let mango = item("item_enchanted_mango");
    s.hero(hero)
        .buy(mango)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>())
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    assert_eq!(s.view(hero).item_mute(mango), Duration::ZERO);

    s.hero(hero)
        .at(ARENA_WEST)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(6.s());
    s.hero(hero)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    assert!(s.view(hero).item_mute(mango) > Duration::ZERO);
    s.advance(6.2.s());
    assert_eq!(s.view(hero).item_mute(mango), Duration::ZERO);

    // 2. Stash round-trip at shop conserves item; away from shop stash swap is refused.
    let stash0 = ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot");
    s.hero(hero).at(shop).move_item(ItemSlot::of::<0>(), stash0);
    assert!(s.view(hero).items[0].is_none() && s.player(hero).stash_slot(0).is_some());

    s.hero(hero)
        .at(ARENA_WEST)
        .try_order(Order::Swap {
            from: stash0,
            to: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotAtShop);

    s.hero(hero).at(shop).move_item(stash0, ItemSlot::of::<0>());
    assert_eq!(s.view(hero).items[0].unwrap().id, mango);
}

#[test]
fn same_tick_purchases_refuse_the_second_and_record_both_attempts_in_replay() {
    use dotaoss_core::Catalogue;
    use dotaoss_core::DOTA_ID;
    use dotaoss_core::item_def;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::Order;
    use dotaoss_proto::OutgoingOrder;
    use dotaoss_proto::Pick;
    use dotaoss_proto::RejectReason;
    use dotaoss_proto::ReplayRecord;
    use dotaoss_proto::RulePreset;
    use dotaoss_proto::ServerMsg;
    use dotaoss_proto::SlotId;
    use dotaoss_proto::Team;
    use dotaoss_proto::TickMode;
    use dotaoss_scenarios::helpers::rules;
    use dotaoss_testkit::draft_match::LocalMatch;
    use dotaoss_testkit::draft_match::MatchConfig;
    use dotaoss_testkit::draft_match::MatchSecrets;

    let secrets = MatchSecrets::from_seed(41);
    let cfg = MatchConfig {
        match_id: 41,
        master_key: secrets.master_key,
        stream: secrets.stream,
        map: DOTA_ID,
        rules: rules(RulePreset::SoloMid),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 600,
        picks: vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        }],
        starting_gold_lost: Vec::new(),
        cheats: false,
        spawn_modifiers: Vec::new(),
        economy_events: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        catalogue: Catalogue::FULL,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
    };

    let (mut local, opening) = LocalMatch::new_recorded_with(&dotaoss_world::KITS, &cfg, &[])
        .expect("recorded local match");
    let cost = item_def(ItemId::BOOTS).expect("boots").cost;
    assert_eq!(cost, 500);

    // Tick 1: opening delivers the first snapshot; verify starting gold (600).
    let view1 = opening[0]
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::Tick(rec) => Some(&rec.view),
            _ => None,
        })
        .expect("tick 1 snapshot");
    assert_eq!(view1.tick, dotaoss_proto::Tick::new(1));
    let starting_gold = view1
        .player(SlotId::of::<0>())
        .expect("player 0")
        .gold()
        .expect("own gold");
    assert_eq!(starting_gold, 600);

    // Tick 2: submit two Boots purchases in the exact same tick (600g buys 1, refuses 2nd).
    let buy = Order::Buy {
        item: ItemId::BOOTS,
    };
    let recorded_buy = dotaoss_proto::RecordedOrder::Unit {
        unit: None,
        order: buy,
        queue: dotaoss_proto::QueueMode::Now,
    };
    let orders = [
        OutgoingOrder {
            seq: 10,
            order: recorded_buy.clone(),
            seen: dotaoss_proto::Tick::new(1),
            layout: None,
        },
        OutgoingOrder {
            seq: 11,
            order: recorded_buy.clone(),
            seen: dotaoss_proto::Tick::new(1),
            layout: None,
        },
    ];
    let step2 = local.step(&[&orders]).expect("tick 2");

    let refusals: Vec<_> = step2[0]
        .iter()
        .filter_map(|msg| match msg {
            ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
            _ => None,
        })
        .collect();
    assert_eq!(refusals, vec![(11, RejectReason::NotEnoughGold)]);

    let view2 = step2[0]
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::Tick(rec) => Some(&rec.view),
            _ => None,
        })
        .expect("tick 2 snapshot");
    assert_eq!(view2.tick, dotaoss_proto::Tick::new(2));
    let player2 = view2.player(SlotId::of::<0>()).expect("player 0");
    assert_eq!(player2.gold(), Some(starting_gold - cost));
    let hero = view2.unit(player2.unit.expect("hero")).expect("hero view");
    assert_eq!(
        hero.items
            .iter()
            .flatten()
            .filter(|i| i.id == ItemId::BOOTS)
            .count(),
        1
    );

    // Replay tape keeps BOTH admitted purchase attempts for tick 2.
    let tape = local.take_records();
    let tick2_orders = tape
        .into_iter()
        .find_map(|rec| match rec {
            ReplayRecord::Orders { tick, orders } if tick == dotaoss_proto::Tick::new(2) => {
                Some(orders)
            }
            _ => None,
        })
        .expect("replay records tick 2 orders");
    assert_eq!(tick2_orders.len(), 2);
    assert!(tick2_orders.iter().all(|o| {
        o.slot == SlotId::of::<0>()
            && matches!(&o.order, dotaoss_proto::RecordedOrder::Unit { order, .. } if order == &buy)
    }));
}
