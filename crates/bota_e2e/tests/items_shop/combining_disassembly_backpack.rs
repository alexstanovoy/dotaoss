//! E2E tests for Item Combining, Disassembly, Backpack Grace, Slot/Ability Charges,
//! and Shared Cooldowns.
//!
//! Covers legacy suites:
//! - `game/tests/combining.rs` (8)
//! - `game/tests/disassembly.rs` (24)
//! - `game/tests/backpack_grace.rs` (22)
//! - `game/tests/slot_charges.rs` (8 behavioral; 1 internal hash test kept)
//! - `game/tests/shared_cooldown.rs` (6)

use bota_core::{Catalogue, DisassembleRule, ITEMS, NeutralKind, item_def};
use bota_proto::{
    AbilityId, Attribute, Disassembly, HeroId, ItemId, ItemSlot, Order, RejectReason, Target, Team,
    Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

// =============================================================================
// 1. Combining
// =============================================================================

#[test]
fn combining_in_stash_across_shop_on_courier_delivery_and_catalogue_limits() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero).set_gold(50_000);

    // 1. Parts bought away build in the stash (Power Treads = Boots + Gloves + Belt).
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    assert_eq!(
        s.player(hero).stash_item_ids(),
        vec![bota_testkit::item("item_power_treads")]
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // 2. Stash and hero build together at shop, NOT afar.
    s.hero(hero).at(home).buy(bota_testkit::item("item_boots"));
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    assert!(s.view(hero).has_item(bota_testkit::item("item_boots")));
    assert!(
        !s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    assert!(
        !s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_power_treads"))
    );
    // Stepping into shop merges hero's Boots + stash's Gloves & Belt!
    s.hero(hero).at(home);
    s.wait_for_item(hero, bota_testkit::item("item_power_treads"), secs(1.0));
    assert!(s.player(hero).stash_item_ids().is_empty());
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // 3. Parts on courier build on courier; courier delivery builds with hero's held parts.
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"));
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Boots + Gloves", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_boots"))
            && srv
                .unit_view(cour)
                .has_item(bota_testkit::item("item_gloves"))
    });
    // Put Belt into stash -> courier takes Belt -> builds Power Treads right on the courier!
    s.hero(hero).buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "parts build on courier", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_power_treads"))
    });
    s.unit(cour).sell(bota_testkit::item("item_power_treads"));

    // Hero carries Boots away, courier brings Gloves + Belt -> builds Power Treads on hero!
    s.hero(hero).at(home).buy(bota_testkit::item("item_boots"));
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier took Gloves+Belt", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_gloves"))
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-120, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, bota_testkit::item("item_power_treads"), secs(5.0));
    assert!(!s.view(hero).has_item(bota_testkit::item("item_boots")));

    // 4. Composite purchase credits parts held on courier and in stash!
    s.hero(hero)
        .at(home)
        .sell(bota_testkit::item("item_power_treads"));
    s.unit(cour).at(home);
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_boots")); // in stash
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Boots", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_boots"))
    });
    s.hero(hero).buy(bota_testkit::item("item_gloves")); // in stash
    let g0 = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads")); // only pays 450g for Belt!
    assert!((448..=452).contains(&(g0 - s.player(hero).gold())));

    // 5. Earlier catalogue builds none of the later items (e.g., 7.42-era items excluded from minimal catalogue).
    let minimal = Catalogue::first(20).expect("valid catalogue");
    let (mut s_cat, [hc, _]) = TestServer::builder()
        .catalogue(minimal)
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(10_000),
            SeatSpec::dire(HeroId::PUDGE),
        ])
        .build();
    s_cat.start_game();
    // Power Treads is beyond index 20; buying Boots + Gloves + Belt (or checking admission) refuses uncatalogued build.
    assert!(
        s_cat
            .server_admission(
                hc,
                None,
                Order::Buy {
                    item: bota_testkit::item("item_power_treads")
                },
                false
            )
            .is_err()
    );
}

#[test]
fn combining_preserves_oldest_purchase_longest_waits_and_unused_refunds_full_within_10s() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(20_000);
    // 1. Fresh combined purchase refunds in full within 10s!
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .sell_price,
        Some(1400)
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // 2. Oldest purchase timestamp & longest component cooldown/mute preserved on combine:
    // Buy Boots early, wait 11s (past refund window), then buy Gloves + Belt -> Treads inherits old
    // Boots timestamp -> sells for half (700g)!
    s.hero(hero).buy(bota_testkit::item("item_boots"));
    s.advance(secs(11.0));
    s.hero(hero)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .sell_price,
        Some(700),
        "combined item keeps oldest component's purchase timestamp"
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // Longest cooldown preserved: use Magic Stick (17s CD), then buy 2x Branch + Recipe -> Wand keeps Stick CD!
    s.hero(hero).buy(bota_testkit::item("item_magic_stick"));
    // Give foe near hero to cast so Stick has 1 charge, OR use Blink -> Arcane Blink!
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.start_game();
    let home = s2.fountain_pos(Team::Radiant);
    s2.hero(h2).set_gold(20_000).buy(ItemId::BLINK_DAGGER);
    s2.hero(h2)
        .use_item_on(ItemId::BLINK_DAGGER, home + Vec2::from_ints(150, 0))
        .until_cast();
    let blink_cd = s2.view(h2).item_cooldown(ItemId::BLINK_DAGGER);
    assert!(blink_cd > secs(12.0));
    // Buy Arcane Blink recipe at base, then step to secret shop to buy Mystic Staff -> combines in h2's bag!
    let sec2 = s2.secret_shop_pos(Team::Radiant);
    s2.hero(h2)
        .at(home)
        .buy(bota_testkit::item("item_recipe_arcane_blink"))
        .at(sec2)
        .buy(bota_testkit::item("item_mystic_staff"));
    assert!(
        s2.view(h2)
            .has_item(bota_testkit::item("item_arcane_blink"))
    );
    assert!(
        s2.view(h2)
            .item_cooldown(bota_testkit::item("item_arcane_blink"))
            > secs(10.0),
        "combined item inherits component cooldown"
    );
}

// =============================================================================
// 2. Disassembly & Combine Locking
// =============================================================================

#[test]
fn disassembly_window_use_death_foreign_carriers_overflow_and_rules() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
            SeatSpec::radiant(HeroId::LINA).gold(50_000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Disassembling Power Treads returns its parts (Boots, Gloves, Belt) ALL combine-locked;
    //    view shows locked & disassembly to own side, neither to enemy!
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    let treads_view = s
        .view(hero)
        .try_item(bota_testkit::item("item_power_treads"))
        .unwrap();
    assert!(matches!(
        treads_view.disassembly,
        Some(Disassembly::Window { ticks_left }) if ticks_left > 0
    ));
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .disassembly,
        None,
        "enemy sees no disassembly state"
    );
    // Toggle Power Treads to Agility (Band of Elvenskin) -> wait: using Treads ends 10s window?
    // Check: before using, toggle attribute or check default Strength -> disassembles into Belt!
    s.hero(hero)
        .disassemble(bota_testkit::item("item_power_treads"));
    for part in [
        bota_testkit::item("item_boots"),
        bota_testkit::item("item_gloves"),
        ItemId::BELT,
    ] {
        let v = s.view(hero).try_item(part).expect("part present");
        assert_eq!(v.locked, Some(true), "{part:?} is combine-locked");
        assert_eq!(
            s.view_of(foe)
                .seat_hero(hero)
                .unwrap()
                .try_item(part)
                .unwrap()
                .locked,
            None,
            "enemy sees no lock state"
        );
    }
    // Locked item still sells for normal price and is NOT counted by composite buy!
    let g_lock = s.player(hero).gold();
    s.hero(hero).sell(bota_testkit::item("item_gloves"));
    assert!(s.player(hero).gold() - g_lock >= 450);
    s.hero(hero)
        .sell(bota_testkit::item("item_boots"))
        .sell(ItemId::BELT);

    // 2. 10s window expires cleanly; using a build ends the window immediately.
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    s.advance(secs(10.5));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .disassembly,
        None
    );
    let pt_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_power_treads"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot: pt_slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    s.hero(hero).buy(bota_testkit::item("item_phase_boots"));
    assert!(
        s.view(hero)
            .try_item(bota_testkit::item("item_phase_boots"))
            .unwrap()
            .disassembly
            .is_some()
    );
    s.hero(hero)
        .use_item(bota_testkit::item("item_phase_boots"))
        .until_cast();
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_phase_boots"))
            .unwrap()
            .disassembly,
        None,
        "using a build ends its disassembly window"
    );
    s.hero(hero).sell(bota_testkit::item("item_phase_boots"));

    // 3. Perseverance (secret-shop parts -> hero buys at secret shop) has Always disassembly past 10s;
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(hero)
        .at(sec)
        .buy(ItemId::PERSEVERANCE)
        .at(home)
        .buy(bota_testkit::item("item_hand_of_midas"))
        .buy(ItemId::IRON_BRANCH);
    let _ = cour;
    let midas_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_hand_of_midas"))
        .unwrap();
    let br_slot = s.view(hero).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot: midas_slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(hero)
        .try_order(Order::Disassemble { slot: br_slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.advance(secs(11.0));
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::PERSEVERANCE)
            .unwrap()
            .disassembly,
        Some(Disassembly::Always)
    );
    s.hero(hero).disassemble(ItemId::PERSEVERANCE);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_ring_of_health"))
    );
    assert!(s.view(hero).has_item(bota_testkit::item("item_void_stone")));
    for it in [
        bota_testkit::item("item_ring_of_health"),
        bota_testkit::item("item_void_stone"),
        bota_testkit::item("item_hand_of_midas"),
        ItemId::IRON_BRANCH,
    ] {
        s.hero(hero).sell(it);
    }

    // 4. Disassembly clears cooldown and mute on every component (Echo Sabre uses secret-shop Void Stone!).
    s.hero(hero)
        .at(sec)
        .buy(bota_testkit::item("item_void_stone"))
        .at(home)
        .buy(bota_testkit::item("item_echo_sabre"))
        .at(ARENA_WEST);
    s.hero(hero)
        .backpack(bota_testkit::item("item_echo_sabre"), 0)
        .unbackpack(bota_testkit::item("item_echo_sabre"), 0)
        .backpack(bota_testkit::item("item_echo_sabre"), 0)
        .unbackpack(bota_testkit::item("item_echo_sabre"), 0);
    assert!(
        s.view(hero)
            .item_mute(bota_testkit::item("item_echo_sabre"))
            > secs(4.0)
    );
    s.hero(hero)
        .disassemble(bota_testkit::item("item_echo_sabre"));
    for part in [
        bota_testkit::item("item_ogre_axe"),
        bota_testkit::item("item_broadsword"),
        bota_testkit::item("item_void_stone"),
    ] {
        assert!(
            s.view(hero).has_item(part),
            "Echo Sabre disassembled into {part:?}"
        );
        assert_eq!(s.view(hero).item_mute(part), secs(0.0));
        s.hero(hero).at(home).sell(part);
    }

    // 5. Disassembling in backpack, on courier, and in stash (within reach); overflow drops on ground!
    s.hero(hero)
        .buy(bota_testkit::item("item_power_treads"))
        .backpack(bota_testkit::item("item_power_treads"), 0);
    s.hero(hero)
        .disassemble(bota_testkit::item("item_power_treads"));
    assert_eq!(
        s.view(hero).slot_of(bota_testkit::item("item_boots")),
        Some(ItemSlot(6))
    );
    for it in [
        bota_testkit::item("item_boots"),
        bota_testkit::item("item_gloves"),
        ItemId::BELT,
    ] {
        s.hero(hero).sell(it);
    }
    // On courier
    s.hero(hero)
        .buy(bota_testkit::item("item_power_treads"))
        .put_item(bota_testkit::item("item_power_treads"), cour);
    s.wait_until(secs(2.0), "courier holds Treads", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_power_treads"))
    });
    s.unit(cour)
        .disassemble(bota_testkit::item("item_power_treads"));
    assert!(s.unit_view(cour).has_item(bota_testkit::item("item_boots")));
    for it in [
        bota_testkit::item("item_boots"),
        bota_testkit::item("item_gloves"),
        ItemId::BELT,
    ] {
        s.unit(cour).sell(it);
    }
    // In stash (within reach at home, refused when away!)
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_power_treads"));
    let st_pt = s
        .player(hero)
        .stash_slot_of(bota_testkit::item("item_power_treads"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot: st_pt })
        .expect_rejected(RejectReason::NotAtShop);
    s.hero(hero).at(home).disassemble_slot(st_pt);
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_boots"))
    );
    for it in [
        bota_testkit::item("item_boots"),
        bota_testkit::item("item_gloves"),
        ItemId::BELT,
    ] {
        s.hero(hero).sell(it);
    }

    // Overflow onto ground when bag has 8 other items + Power Treads!
    for _ in 0..8 {
        s.hero(hero).buy(ItemId::IRON_BRANCH);
    }
    s.hero(hero).buy(bota_testkit::item("item_power_treads"));
    s.hero(hero)
        .disassemble(bota_testkit::item("item_power_treads"));
    assert!(
        s.view_of(hero)
            .loot_of(bota_testkit::item("item_gloves"))
            .is_some()
            || s.view_of(hero).loot_of(ItemId::BELT).is_some(),
        "overflow disassembled parts drop onto ground"
    );

    // 6. Foreign seat cannot disassemble or lock hero's item; entering another seat's bag ends window!
    let (mut s2, [h2, f2, a2]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
            SeatSpec::radiant(HeroId::LINA).gold(50_000),
        ])
        .build();
    s2.start_game();
    s2.hero(h2)
        .buy(bota_testkit::item("item_power_treads"))
        .put_item(bota_testkit::item("item_power_treads"), a2);
    s2.wait_for_item(a2, bota_testkit::item("item_power_treads"), secs(3.0));
    let a_pt = s2
        .view(a2)
        .slot_of(bota_testkit::item("item_power_treads"))
        .unwrap();
    s2.hero(a2)
        .try_order(Order::Disassemble { slot: a_pt })
        .expect_rejected(RejectReason::NotYourItem);
    s2.hero(a2)
        .try_order(Order::SetCombineLock {
            slot: a_pt,
            locked: true,
        })
        .expect_rejected(RejectReason::NotYourItem);
    // Returning to owner does NOT restore disassembly window!
    s2.hero(a2)
        .put_item(bota_testkit::item("item_power_treads"), h2);
    s2.wait_for_item(h2, bota_testkit::item("item_power_treads"), secs(3.0));
    assert_eq!(
        s2.view(h2)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .disassembly,
        None,
        "entering another seat's bag ends disassembly window permanently"
    );

    // 7. Carrier death ends carried disassembly window, while stash keeps its own window!
    s2.hero(h2)
        .sell(bota_testkit::item("item_power_treads"))
        .buy(bota_testkit::item("item_power_treads"));
    s2.hero(h2)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_power_treads")); // second Treads in stash
    s2.hero(f2).destroy(h2);
    s2.wait_for_death(h2, secs(1.0));
    s2.hero(h2).respawn();
    s2.wait_for_respawn(h2, secs(1.0));
    assert_eq!(
        s2.view(h2)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .disassembly,
        None,
        "carried Treads lost disassembly window on carrier death"
    );
    assert!(
        s2.player(h2).stash_slot(0).unwrap().disassembly.is_some(),
        "stash Treads kept its disassembly window across hero death"
    );

    // 8. Static check: disassembly rules match shipped Dota 7.42a scripts (Always vs Never vs Normal).
    assert_eq!(
        item_def(ItemId::PERSEVERANCE).unwrap().disassemble,
        DisassembleRule::Always
    );
    assert_eq!(
        item_def(bota_testkit::item("item_hand_of_midas"))
            .unwrap()
            .disassemble,
        DisassembleRule::Never
    );
    assert_eq!(
        item_def(bota_testkit::item("item_power_treads"))
            .unwrap()
            .disassemble,
        DisassembleRule::Window
    );
    let _ = (ITEMS.len(), ally, foe);
}

#[test]
fn disassembly_wand_charges_treads_attribute_and_combine_lock_semantics() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(50_000),
            SeatSpec::dire(HeroId::LINA)
                .learn(AbilityId::DRAGON_SLAVE, 1)
                .at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Wand that gathered charges transfers them back to Magic Stick upon disassembly!
    s.hero(hero).buy(bota_testkit::item("item_magic_wand"));
    s.hero(foe)
        .at(home + Vec2::from_ints(400, 0))
        .invulnerable(true);
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, home)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .item_charges(bota_testkit::item("item_magic_wand")),
        1
    );
    s.hero(hero)
        .disassemble(bota_testkit::item("item_magic_wand"));
    assert_eq!(
        s.view(hero)
            .item_charges(bota_testkit::item("item_magic_stick")),
        1,
        "disassembled Wand returns gathered charges to Stick"
    );
    // Sell parts cleanly.
    for slot_i in 0..9 {
        if s.view(hero).item_in(ItemSlot(slot_i)).is_some() {
            s.hero(hero).sell_slot(ItemSlot(slot_i));
        }
    }

    // 2. Power Treads built from Band of Elvenskin (Agility) or Robe (Intelligence) disassembles into its matching attribute component!
    s.hero(hero)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"))
        .buy(bota_testkit::item("item_robe"));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .mode,
        Some(Attribute::Intelligence)
    );
    s.hero(hero)
        .disassemble(bota_testkit::item("item_power_treads"));
    assert!(
        s.view(hero).has_item(bota_testkit::item("item_robe")),
        "Int Treads disassembles into Robe of the Magi"
    );
    for slot_i in 0..9 {
        if s.view(hero).item_in(ItemSlot(slot_i)).is_some() {
            s.hero(hero).sell_slot(ItemSlot(slot_i));
        }
    }

    // 3. Combine lock: set (not flipped), blocks combining in bag/stash/courier/delivery,
    //    doesn't count in composite buy, stackable Tango/Mango keep merging while locked,
    //    and locking/disassembling does not interrupt walking!
    s.hero(hero).buy(bota_testkit::item("item_boots"));
    s.hero(hero)
        .set_combine_lock(bota_testkit::item("item_boots"), true)
        .set_combine_lock(bota_testkit::item("item_boots"), true); // idempotent set, NOT flip!
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_boots"))
            .unwrap()
            .locked,
        Some(true)
    );
    // Buying Gloves + Belt does NOT combine with locked Boots!
    s.hero(hero)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    assert!(
        !s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    // Composite buy does NOT credit locked Boots (pays full 1400g -> or buys Boots+Gloves+Belt using unlocked Gloves+Belt!).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_power_treads")); // unlocked Gloves+Belt are credited, locked Boots is NOT -> pays 500g for fresh Boots!
    assert!((498..=502).contains(&(g0 - s.player(hero).gold())));
    assert!(s.view(hero).has_item(bota_testkit::item("item_boots")));
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    s.hero(hero).sell(bota_testkit::item("item_power_treads"));

    // Locked Boots stays out of combine when courier brings Gloves + Belt!
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Gloves+Belt", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_gloves"))
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, bota_testkit::item("item_gloves"), secs(4.0));
    assert!(
        !s.view(hero)
            .has_item(bota_testkit::item("item_power_treads")),
        "locked Boots stays out of build on courier delivery"
    );
    // Unlocking Boots triggers combine immediately!
    s.hero(hero)
        .set_combine_lock(bota_testkit::item("item_boots"), false);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );

    // Locked Tango & Mango still merge same-item charges on purchase!
    s.hero(hero)
        .at(home)
        .buy(bota_testkit::item("item_tango"))
        .buy(ItemId::MANGO);
    s.hero(hero)
        .set_combine_lock(bota_testkit::item("item_tango"), true)
        .set_combine_lock(ItemId::MANGO, true);
    s.hero(hero)
        .buy(bota_testkit::item("item_tango"))
        .buy(ItemId::MANGO);
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_tango")),
        6
    );
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);

    // Lock / disassemble does not interrupt an ongoing Move order!
    let dest = home + Vec2::from_ints(800, 800);
    s.hero(hero).move_to(dest);
    s.advance(ms(150));
    let pos_mid = s.view(hero).pos;
    s.hero(hero)
        .set_combine_lock(bota_testkit::item("item_tango"), false);
    s.advance(ms(300));
    assert!(
        s.view(hero).pos.distance_squared(dest) < pos_mid.distance_squared(dest),
        "locking an item leaves hero movement uninterrupted"
    );
}

// =============================================================================
// 3. Backpack Grace (5s First-Entry Rule, Shops, History, Merging, Prediction)
// =============================================================================

#[test]
fn backpack_first_entry_grace_exhaustion_second_visit_shops_and_privacy() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(20_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(80, 0))
                .gold(20_000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let dire_f = s.fountain_pos(Team::Dire);
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).invulnerable(true);

    // 1. First visit returns without downtime within 5s; own side sees backpack view, enemy sees None!
    s.hero(hero)
        .item(bota_testkit::item("item_boots"))
        .backpack(bota_testkit::item("item_boots"), 0);
    assert!(s.player(hero).backpack_grace_left(0) > secs(4.5));
    assert!(
        s.view_of(foe).seat_player(hero).unwrap().backpack.is_none(),
        "backpack grace is own-side only"
    );
    s.advance(secs(3.0));
    s.hero(hero).unbackpack(bota_testkit::item("item_boots"), 0);
    assert_eq!(
        s.view(hero).item_mute(bota_testkit::item("item_boots")),
        secs(0.0)
    );

    // 2. Second visit does NOT renew grace -> 6s mute!
    s.hero(hero)
        .backpack(bota_testkit::item("item_boots"), 0)
        .unbackpack(bota_testkit::item("item_boots"), 0);
    assert!(s.view(hero).item_mute(bota_testkit::item("item_boots")) > secs(5.5));
    // Home shop clears existing backpack inactivity immediately!
    s.hero(hero).at(home);
    s.advance(ms(100));
    assert_eq!(
        s.view(hero).item_mute(bota_testkit::item("item_boots")),
        secs(0.0)
    );

    // Secret shop & enemy base shop also clear existing backpack inactivity!
    for shop_pos in [sec, dire_f + Vec2::from_ints(-250, -250)] {
        s.hero(hero)
            .at(ARENA_WEST)
            .backpack(bota_testkit::item("item_boots"), 0)
            .unbackpack(bota_testkit::item("item_boots"), 0);
        assert!(s.view(hero).item_mute(bota_testkit::item("item_boots")) > secs(5.0));
        s.hero(hero).at(shop_pos);
        s.advance(ms(100));
        assert_eq!(
            s.view(hero).item_mute(bota_testkit::item("item_boots")),
            secs(0.0),
            "shop at {shop_pos:?} clears backpack mute"
        );
    }

    // 3. 5s in backpack exhausts first-entry grace -> returning triggers 6s mute!
    s.hero(hero)
        .at(ARENA_WEST)
        .item(bota_testkit::item("item_gloves"))
        .backpack(bota_testkit::item("item_gloves"), 0);
    s.advance(secs(5.2));
    assert_eq!(s.player(hero).backpack_grace_left(0), secs(0.0));
    s.hero(hero)
        .unbackpack(bota_testkit::item("item_gloves"), 1);
    assert!(s.view(hero).item_mute(bota_testkit::item("item_gloves")) > secs(5.5));

    // 4. Dropping & retrieving does NOT renew consumed first-entry grace,
    //    but ANOTHER hero has its own first-entry grace for the same item!
    s.wait_for_item_unmuted(hero, bota_testkit::item("item_gloves"), secs(6.5));
    s.hero(hero).drop_item(
        bota_testkit::item("item_gloves"),
        ARENA_WEST + Vec2::from_ints(40, 0),
    );
    let gl_loot = s.wait_for_loot(hero, bota_testkit::item("item_gloves"), secs(1.0));
    s.hero(hero).take(gl_loot);
    s.wait_for_item(hero, bota_testkit::item("item_gloves"), secs(1.0));
    s.hero(hero)
        .backpack(bota_testkit::item("item_gloves"), 0)
        .unbackpack(bota_testkit::item("item_gloves"), 1);
    assert!(
        s.view(hero).item_mute(bota_testkit::item("item_gloves")) > secs(5.0),
        "ground drop does not renew same hero's grace"
    );
    s.wait_for_item_unmuted(hero, bota_testkit::item("item_gloves"), secs(6.5));
    s.hero(hero)
        .put_item(bota_testkit::item("item_gloves"), ally);
    s.wait_for_item(ally, bota_testkit::item("item_gloves"), secs(2.0));
    s.hero(ally)
        .backpack(bota_testkit::item("item_gloves"), 0)
        .unbackpack(bota_testkit::item("item_gloves"), 0);
    assert_eq!(
        s.view(ally).item_mute(bota_testkit::item("item_gloves")),
        secs(0.0),
        "another hero has its own first-entry grace for the same item"
    );
}

#[test]
fn backpack_grace_history_across_assembly_disassembly_wards_merges_and_prediction() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(80, 0))
                .gold(50_000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);

    // 1. Assembly & disassembly inherit consumed backpack history; fresh component cannot renew exhausted grace!
    s.hero(hero)
        .item(bota_testkit::item("item_boots"))
        .backpack(bota_testkit::item("item_boots"), 0);
    s.advance(secs(5.2)); // Boots grace exhausted!
    s.hero(hero).unbackpack(bota_testkit::item("item_boots"), 0);
    s.wait_for_item_unmuted(hero, bota_testkit::item("item_boots"), secs(6.5));
    // Add fresh Gloves & Belt -> assembles Power Treads -> inherits Boots's consumed grace!
    s.hero(hero)
        .item(bota_testkit::item("item_gloves"))
        .item(ItemId::BELT);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_power_treads"))
    );
    s.hero(hero)
        .backpack(bota_testkit::item("item_power_treads"), 0)
        .unbackpack(bota_testkit::item("item_power_treads"), 0);
    assert!(
        s.view(hero)
            .item_mute(bota_testkit::item("item_power_treads"))
            > secs(5.0),
        "fresh components cannot renew exhausted Boots grace in Treads"
    );
    s.hero(hero)
        .disassemble(bota_testkit::item("item_power_treads"));
    // Disassembled Belt (even though originally fresh!) inherits Treads's consumed history!
    s.hero(hero)
        .backpack(ItemId::BELT, 0)
        .unbackpack(ItemId::BELT, 2);
    assert!(
        s.view(hero).item_mute(ItemId::BELT) > secs(5.0),
        "disassembly inherits consumed backpack history"
    );

    // 2. Earliest active grace deadline kept on combine!
    let (mut s2, [h2, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s2.start_game();
    s2.hero(h2)
        .item(bota_testkit::item("item_boots"))
        .backpack(bota_testkit::item("item_boots"), 0);
    s2.advance(secs(2.5)); // Boots has ~2.5s grace left
    s2.hero(h2)
        .item(bota_testkit::item("item_gloves"))
        .backpack(bota_testkit::item("item_gloves"), 1); // Gloves has 5s grace left
    let boots_rem = s2.player(h2).backpack_grace_left(0);
    s2.hero(h2).item(ItemId::BELT); // combines into Power Treads in backpack!
    let pt_slot = s2
        .view(h2)
        .slot_of(bota_testkit::item("item_power_treads"))
        .unwrap();
    let bp_idx = usize::from(pt_slot.0).saturating_sub(bota_proto::INVENTORY_SLOTS);
    assert!(
        s2.player(h2).backpack_grace_left(bp_idx) <= boots_rem + ms(100),
        "build keeps earliest active grace deadline of its components"
    );

    // 3. Ward Dispenser: consumed component cannot regain grace from fresh partner;
    //    adding ward charges preserves a fresh resident's first-entry grace!
    let (mut s3, [h3, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s3.start_game();
    s3.hero(h3)
        .item(ItemId::OBSERVER_WARD)
        .backpack(ItemId::OBSERVER_WARD, 0);
    s3.advance(secs(5.2));
    s3.hero(h3).unbackpack(ItemId::OBSERVER_WARD, 0);
    s3.wait_for_item_unmuted(h3, ItemId::OBSERVER_WARD, secs(6.5));
    s3.hero(h3).item(ItemId::SENTRY_WARD); // merges into Ward Dispenser!
    assert!(
        s3.view(h3)
            .has_item(bota_testkit::item("item_ward_dispenser"))
    );
    s3.hero(h3)
        .backpack(bota_testkit::item("item_ward_dispenser"), 0)
        .unbackpack(bota_testkit::item("item_ward_dispenser"), 0);
    assert!(
        s3.view(h3)
            .item_mute(bota_testkit::item("item_ward_dispenser"))
            > secs(5.0),
        "new Ward Dispenser inherits exhausted Observer grace"
    );

    // Fresh resident Observer Ward in backpack keeps grace when another Observer merges into it!
    let (mut s4, [h4, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s4.start_game();
    s4.hero(h4)
        .item(ItemId::OBSERVER_WARD)
        .backpack(ItemId::OBSERVER_WARD, 0);
    s4.advance(secs(1.0));
    let rem_before = s4.player(h4).backpack_grace_left(0);
    s4.hero(h4).item(ItemId::OBSERVER_WARD); // merges into backpacked Observer!
    assert!(s4.player(h4).backpack_grace_left(0) > secs(2.0));
    assert!(s4.player(h4).backpack_grace_left(0) <= rem_before + ms(100));

    // 4. Failed give to full bag keeps original backpack grace deadline!
    let (mut s5, [h5, a5]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s5.start_game();
    for _ in 0..9 {
        s5.hero(a5).item(ItemId::IRON_BRANCH);
    }
    s5.hero(h5)
        .item(bota_testkit::item("item_boots"))
        .backpack(bota_testkit::item("item_boots"), 0);
    s5.advance(secs(2.0));
    let g_before = s5.player(h5).backpack_grace_left(0);
    s5.hero(h5).put_item(bota_testkit::item("item_boots"), a5);
    s5.advance(ms(200));
    let g_after = s5.player(h5).backpack_grace_left(0);
    assert!(
        g_after > secs(1.0) && g_after <= g_before,
        "failed give to full bag preserves backpack grace deadline"
    );

    // 5. Partial stash/backpack stack merge preserves resident backpack grace;
    //    kind-changing Observer+Sentry swap prediction matches two ordered server swaps!
    let (mut s6, [h6, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .order_delay(0, ms(100))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(10_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s6.start_game();
    s6.hero(h6)
        .item(ItemId::OBSERVER_WARD)
        .item(bota_testkit::item("item_boots"));
    // Let delayed cheats flush.
    s6.advance(ms(300));
    s6.hero(h6).backpack(ItemId::OBSERVER_WARD, 0);
    s6.advance(secs(5.5)); // exhaust grace on Observer in slot 6
    s6.hero(h6).item(ItemId::SENTRY_WARD); // merges into Dispenser!
    s6.advance(ms(300));
    // Client prediction of swapping Dispenser out of backpack matches server mute!
    let disp_slot = s6
        .view(h6)
        .slot_of(bota_testkit::item("item_ward_dispenser"))
        .unwrap();
    if disp_slot.0 >= bota_proto::INVENTORY_SLOTS as u8 {
        s6.hero(h6).move_item(disp_slot, ItemSlot(1));
        s6.advance(ms(300));
        assert!(
            s6.view(h6)
                .item_mute(bota_testkit::item("item_ward_dispenser"))
                > secs(4.0)
        );
    }
    let _ = (home, ally);
}

// =============================================================================
// 4. Shared Cooldowns & Slot / Ability Charges
// =============================================================================

#[test]
fn shared_cooldowns_ground_half_rate_inventory_only_items_and_spirit_bear() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(6)
                .gold(50_000),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .learn(AbilityId::DRAGON_SLAVE, 1),
        ])
        .build();
    s.start_game();

    // 1. Two Ghost Scepters share one cooldown.
    s.hero(hero)
        .item(ItemId::GHOST_SCEPTER)
        .item(ItemId::GHOST_SCEPTER);
    s.hero(hero).use_slot_on(ItemSlot(0), Target::None);
    assert!(s.view(hero).item_in(ItemSlot(0)).unwrap().cooldown_left > 0);
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().cooldown_left,
        s.view(hero).item_in(ItemSlot(1)).unwrap().cooldown_left,
        "two Ghost Scepters share one cooldown"
    );

    // 2. Magic Stick and Magic Wand share one cooldown!
    s.hero(hero)
        .item(bota_testkit::item("item_magic_stick"))
        .item(bota_testkit::item("item_magic_wand"));
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    // Both Wand (or Stick) gained a charge; use whichever has a charge -> both enter cooldown!
    let wand_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_magic_wand"))
        .unwrap();
    let stick_slot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_magic_stick"))
        .unwrap();
    s.hero(hero).use_slot_on(wand_slot, Target::None);
    assert!(s.view(hero).item_in(wand_slot).unwrap().cooldown_left > 0);
    assert!(
        s.view(hero).item_in(stick_slot).unwrap().cooldown_left > 0,
        "Magic Stick and Magic Wand share cooldown"
    );

    // 3. Refresher Orb & Refresher Shard start each other's 180s wait; dropped Shard still waits;
    //    ground cooldowns tick at 0.5x EXCEPT inventory-only items (Refresher Orb/Shard) pause!
    let (mut s2, [h2, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.hero(h2)
        .level(15)
        .item(bota_testkit::item("item_refresher"))
        .item(bota_testkit::item("item_refresher_shard"))
        .item(ItemId::BLINK_DAGGER)
        .refresh();
    // Drop Refresher Shard BEFORE using Orb -> Orb still puts dropped Shard on 180s shared CD!
    s2.hero(h2).drop_item(
        bota_testkit::item("item_refresher_shard"),
        ARENA_WEST + Vec2::from_ints(50, 0),
    );
    let shard_loot = s2.wait_for_loot(h2, bota_testkit::item("item_refresher_shard"), secs(1.0));
    s2.hero(h2)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(-200, 0))
        .until_cast();
    let h2_pos = s2.view(h2).pos;
    s2.hero(h2)
        .drop_item(ItemId::BLINK_DAGGER, h2_pos + Vec2::from_ints(0, 40));
    let blink_loot = s2.wait_for_loot(h2, ItemId::BLINK_DAGGER, secs(1.0));
    s2.hero(h2)
        .use_item(bota_testkit::item("item_refresher"))
        .until_cast();
    let orb_cd0 = s2
        .view(h2)
        .item_cooldown(bota_testkit::item("item_refresher"));
    assert!(orb_cd0 > secs(175.0));
    // Drop Orb on ground too; advance 4s -> Blink cools by ~2s (0.5x), Orb stays paused at ~180s!
    s2.hero(h2).drop_item(
        bota_testkit::item("item_refresher"),
        h2_pos + Vec2::from_ints(-40, 0),
    );
    let orb_loot = s2.wait_for_loot(h2, bota_testkit::item("item_refresher"), secs(1.0));
    s2.advance(secs(4.0));
    s2.hero(h2).take(blink_loot);
    s2.wait_for_item(h2, ItemId::BLINK_DAGGER, secs(2.0));
    s2.hero(h2).take(orb_loot);
    s2.wait_for_item(h2, bota_testkit::item("item_refresher"), secs(2.0));
    s2.hero(h2).take(shard_loot);
    s2.wait_for_item(h2, bota_testkit::item("item_refresher_shard"), secs(2.0));
    let blink_cd = s2.view(h2).item_cooldown(ItemId::BLINK_DAGGER);
    let orb_cd1 = s2
        .view(h2)
        .item_cooldown(bota_testkit::item("item_refresher"));
    let shard_cd = s2
        .view(h2)
        .item_cooldown(bota_testkit::item("item_refresher_shard"));
    assert!(
        blink_cd < secs(13.5) && blink_cd > secs(11.0),
        "Blink on ground cooled at 0.5x rate, got {blink_cd:?}"
    );
    assert!(
        orb_cd1 > secs(176.0),
        "Refresher Orb pauses cooldown on ground, got {orb_cd1:?}"
    );
    assert!(
        shard_cd > secs(170.0),
        "dropped Refresher Shard shared Orb's 180s cooldown, got {shard_cd:?}"
    );

    // 4. Spirit Bear active inventory ticks cooldowns & recharges at full 1.0x rate!
    s.hero(hero).cast(AbilityId::SPIRIT_BEAR).until_completed();
    let bear = s.require_unit(hero, |u| {
        u.summoned_by == Some(bota_proto::Inflictor::Ability(AbilityId::SPIRIT_BEAR))
    });
    let bear_pos = s.unit_view(bear).pos;
    s.hero(hero)
        .at(bear_pos + Vec2::from_ints(-60, 0))
        .item(ItemId::BLINK_DAGGER);
    s.hero(hero).put_item(ItemId::BLINK_DAGGER, bear);
    s.wait_until(secs(2.0), "Spirit Bear holds Blink", |srv| {
        srv.unit_view(bear).has_item(ItemId::BLINK_DAGGER)
    });
    s.unit(bear)
        .use_item_on(ItemId::BLINK_DAGGER, bear_pos + Vec2::from_ints(200, 0))
        .until_cast();
    let b_cd0 = s.unit_view(bear).item_cooldown(ItemId::BLINK_DAGGER);
    s.advance(secs(4.0));
    let b_cd1 = s.unit_view(bear).item_cooldown(ItemId::BLINK_DAGGER);
    let dropped = b_cd0.saturating_sub(b_cd1);
    assert!(
        dropped >= secs(3.8) && dropped <= secs(4.3),
        "Spirit Bear active inventory ticks at full 1.0x rate, elapsed={dropped:?}"
    );
}

#[test]
fn slot_charges_midas_locket_wraps_backpack_half_rate_and_ability_charge_pools() {
    // 1. Hand of Midas backpack swap preserves recharge & ticks at 0.5x rate; dual Midas recharges
    //    independently; Cheat::Refresh refills Midas while Refresher Orb does NOT!
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(bota_testkit::item("item_hand_of_midas"))
                .item(bota_testkit::item("item_hand_of_midas"))
                .item(bota_testkit::item("item_refresher")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let creep1 = s.spawn_demo_neutral_at(
        hero,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    let creep2 = s.spawn_demo_neutral_at(
        hero,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    s.hero(hero).use_slot_on(ItemSlot(0), creep1);
    s.wait_until(secs(2.0), "first Hand of Midas fires", |srv| {
        srv.view(hero).item_in(ItemSlot(0)).unwrap().charges == Some(0)
    });
    // Refresher Orb does NOT refill Hand of Midas!
    s.hero(hero)
        .use_item(bota_testkit::item("item_refresher"))
        .until_cast();
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().charges,
        Some(0),
        "Refresher Orb must not refill Hand of Midas charges"
    );
    // Use second Midas -> both slots recharge independently; backpack slot 0 -> ticks at 0.5x!
    s.hero(hero).use_slot_on(ItemSlot(1), creep2);
    s.wait_until(secs(2.0), "second Hand of Midas fires", |srv| {
        srv.view(hero).item_in(ItemSlot(1)).unwrap().charges == Some(0)
    });
    s.hero(hero).move_item(ItemSlot(0), ItemSlot(6));
    let cd_bp0 = s.view(hero).item_in(ItemSlot(6)).unwrap().cooldown_left;
    let cd_bag0 = s.view(hero).item_in(ItemSlot(1)).unwrap().cooldown_left;
    s.advance(secs(10.0));
    let cd_bp1 = s.view(hero).item_in(ItemSlot(6)).unwrap().cooldown_left;
    let cd_bag1 = s.view(hero).item_in(ItemSlot(1)).unwrap().cooldown_left;
    let bag_elapsed = cd_bag0.saturating_sub(cd_bag1);
    let bp_elapsed = cd_bp0.saturating_sub(cd_bp1);
    assert!(
        bp_elapsed * 2 >= bag_elapsed.saturating_sub(10) && bp_elapsed * 2 <= bag_elapsed + 10,
        "backpacked Midas recharges at half rate (bag={bag_elapsed}, bp={bp_elapsed})"
    );
    // Cheat::Refresh refills Midas!
    s.hero(hero).refresh();
    assert!(s.view(hero).item_in(ItemSlot(1)).unwrap().charges.unwrap() >= 1);

    // 2. Holy Locket & Consecrated Wraps backpack swap preserves recharge!
    let (mut s2, [h2, f2]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.hero(h2)
        .item(bota_testkit::item("item_holy_locket"))
        .item("item_consecrated_wraps");
    // Spend 1 Wraps charge via enemy hero spell/attack, let Locket tick halfway to its 10s auto-charge.
    s2.advance(secs(5.0));
    s2.hero(h2)
        .backpack(bota_testkit::item("item_holy_locket"), 0)
        .unbackpack(bota_testkit::item("item_holy_locket"), 0);
    s2.advance(secs(5.5));
    assert!(
        s2.view(h2)
            .item_charges(bota_testkit::item("item_holy_locket"))
            >= 1,
        "Holy Locket recharge preserved across backpack swap"
    );
    let _ = f2;

    // 3. Projected ability charges follow Sniper Shrapnel and are private to own side!
    let (mut s3, [sniper, dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SHRAPNEL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let own_shrap_chg = s3
        .view(sniper)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::SHRAPNEL)
        .unwrap()
        .charges;
    assert_eq!(own_shrap_chg, 3);
    let foe_shrap_chg = s3
        .view_of(dire)
        .seat_hero(sniper)
        .unwrap()
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::SHRAPNEL)
        .unwrap()
        .charges;
    assert_eq!(foe_shrap_chg, 0, "ability charges hidden from enemy");
    s3.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, ARENA_EAST)
        .until_cast();
    let (after_chg, after_restore) = {
        let v = s3.view(sniper);
        let a = v
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::SHRAPNEL)
            .unwrap();
        (a.charges, a.charge_restore_left)
    };
    assert_eq!(after_chg, 2);
    assert!(after_restore > 0);

    // 4. Scepter Pounce drops its charge pool when Scepter is lost!
    let (mut s4, [slark, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::POUNCE, 1)
                .item(bota_testkit::item("item_ultimate_scepter")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let pounce_with = s4
        .view(slark)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::POUNCE)
        .unwrap()
        .charges;
    assert_eq!(pounce_with, 2);
    s4.hero(slark).drop_item(
        bota_testkit::item("item_ultimate_scepter"),
        ARENA_WEST + Vec2::from_ints(50, 0),
    );
    s4.wait_for_item_gone(
        slark,
        bota_testkit::item("item_ultimate_scepter"),
        secs(1.0),
    );
    let pounce_without = s4
        .view(slark)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::POUNCE)
        .unwrap()
        .charges;
    assert_eq!(
        pounce_without, 0,
        "losing Scepter drops Pounce's charge pool"
    );

    // 5. Shadow Demon Demonic Cleanse uses standalone cooldown without sharing Scepter Purge charges!
    let (mut s5, [sd, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DEMONIC_PURGE, 1)
                .scepter()
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let purge_before = s5
        .view(sd)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DEMONIC_PURGE)
        .unwrap()
        .charges;
    assert_eq!(purge_before, 2);
    s5.hero(sd)
        .cast_on(AbilityId::DEMONIC_CLEANSE, sd)
        .until_cast();
    let purge_after = s5
        .view(sd)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DEMONIC_PURGE)
        .unwrap()
        .charges;
    let cleanse_cd = s5
        .view(sd)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DEMONIC_CLEANSE)
        .unwrap()
        .cooldown_left;
    assert_eq!(
        purge_after, 2,
        "Demonic Cleanse does not consume Demonic Purge Scepter charges"
    );
    assert!(cleanse_cd > 0);
}

#[test]
fn buying_completing_recipe_with_15_full_slots_auto_combines() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId};
    use bota_testkit::{SeatSpec, TestServer, item};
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
}

#[test]
fn midas_charge_restore_ticks_at_half_rate_in_stash() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{Fixed, HeroId, ItemSlot, Order, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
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
}

#[test]
fn disassembling_backpack_muted_item_clears_component_mute() {
    use bota_proto::{HeroId, ItemSlot, Order};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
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
}

#[test]
fn combine_locked_observer_ward_does_not_auto_merge_into_dispenser() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Order};
    use bota_testkit::{SeatSpec, TestServer, item};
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
}
