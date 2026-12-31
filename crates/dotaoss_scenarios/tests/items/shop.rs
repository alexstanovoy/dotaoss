//! E2E tests for Shop, Economy, Sell Price, Dead Shop/Purchases, Enemy Base Shop,
//! Purchase Rules, Stacking, Secret Shop, Ordered Inventory, and Flagbearer Gold.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::collections::BTreeSet;
use std::time::Duration;

use dotaoss_client_sdk::{IssuedOrder, purchase_context, purchase_fits, sold_items};
use dotaoss_core::{
    Catalogue, DEMO_ID, DOTA_HOME_SHOPS, DOTA_ID, ITEMS, item_by_key, map_of, rules,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, GoldWhy,
    HERO_ITEM_SLOTS, HeroId, ItemId, ItemSlot, MapId, ObjectiveSet, Order, Payment, RejectReason,
    RulePreset, RuneKind, RuneSet, STASH_SLOTS, SlotId, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item, offset,
};

fn earn_reliable_gold_via_bounty(s: &mut TestServer, seat: SeatHandle) -> i32 {
    let saved = s.view(seat).pos;
    let rel0 = s.player(seat).reliable_gold();
    let rune = s.spawn_rune_visible(seat, RuneKind::Bounty, saved);
    s.hero(seat).at(offset(rune.pos, -60, 0)).take(rune.id);
    s.wait_until(3.s(), "seat picks up bounty rune", |s| {
        s.player(seat).reliable_gold() > rel0
    });
    s.hero(seat).at(saved);
    s.player(seat).reliable_gold() - rel0
}

fn fill_hero_bag_buying(s: &mut TestServer, seat: SeatHandle, it: ItemId) {
    let home = s.fountain_stand_pos(seat.team());
    s.hero(seat).at(home).set_gold(50_000);
    for _ in 0..HERO_ITEM_SLOTS {
        s.hero(seat).buy(it);
    }
}

fn fill_stash_buying(s: &mut TestServer, seat: SeatHandle, it: ItemId) {
    let saved = s.view(seat).pos;
    s.hero(seat).at(ARENA_WEST).set_gold(50_000);
    for _ in 0..STASH_SLOTS {
        s.hero(seat).buy(it);
    }
    s.hero(seat).at(saved);
}

fn dead_shop_arena() -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .fixed_respawn(20.s())
    .build();
    s.start_game();
    (s, hero, foe)
}

fn setup_flagbearer() -> (TestServer, [SeatHandle; 3], EntityId, EntityId, Vec2) {
    let (mut s, [killer, dire, ally]) = TestServer::builder()
        .all_vision(true)
        .rule(|r| {
            r.objectives = ObjectiveSet::NONE;
            r.runes = RuneSet::NONE;
        })
        .seats([
            Seat::rad(HeroId::SVEN),
            Seat::dire(HeroId::PUDGE),
            Seat::rad(HeroId::LINA),
        ])
        .build();
    s.start_game();
    s.set_game_time(59);
    s.wait_until(65.s(), "Dire Flagbearer spawns", |s| {
        s.view_of(killer)
            .units()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer)
    });
    s.world_cheat(Cheat::CreepSpawning { on: false });
    let flag = s
        .view_of(killer)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer)
        .unwrap();
    let (flag_id, flag_pos) = (flag.id, flag.pos);
    let dire_flag_id = s
        .view_of(dire)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer && u.pos == flag_pos)
        .unwrap()
        .id;
    (s, [killer, dire, ally], flag_id, dire_flag_id, flag_pos)
}

// =============================================================================
// 1. Buying, Gold Pools, Merging, Stacking & Sell Price
// =============================================================================

#[test]
fn buying_mango_spends_unreliable_first_stacks_to_cap_and_overflows_bag_and_stash() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    assert!(earn_reliable_gold_via_bounty(&mut s, hero) >= 40);
    let unrel_now = s.player(hero).unreliable_gold().unwrap();
    if unrel_now != 30 {
        s.hero(hero).add_gold(30 - unrel_now);
    }
    let rel0 = s.player(hero).reliable_gold();
    assert_eq!(s.player(hero).unreliable_gold(), Some(30));

    let bought = s
        .measure(hero, |s| {
            s.hero(hero).buy(ItemId::MANGO);
        })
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
    assert_eq!(bought, 1);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 1);
    assert_eq!(s.player(hero).unreliable_gold(), Some(0));
    assert_eq!(s.player(hero).reliable_gold(), rel0 - 35);

    // Unaffordable merge keeps gold, charges, and emits no event.
    let (mut s2, [h2]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([Seat::rad(HeroId::SVEN).gold(80)])
        .build();
    s2.start_game();
    s2.hero(h2).buy(ItemId::MANGO);
    assert_eq!(s2.player(h2).gold(), 15);
    let mark2 = s2.checkpoint();
    s2.hero(h2)
        .try_order(Order::Buy {
            item: ItemId::MANGO,
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert_eq!(
        (
            s2.player(h2).gold(),
            s2.view(h2).item_charges(ItemId::MANGO)
        ),
        (15, 1)
    );
    assert_eq!(s2.events_for(h2).since(mark2).len(), 0);

    // Mango caps at 3 charges/slot in bag and stash.
    s.hero(hero).set_gold(5000);
    for _ in 0..3 {
        s.hero(hero).buy(ItemId::MANGO);
    }
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(3)
    );
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(1)
    );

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
            Seat::rad(HeroId::SVEN).gold(5000),
            Seat::rad(HeroId::LINA).gold(5000),
        ])
        .build();
    s.start_game();
    s.hero(hero)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .set_pools(100, 10)
        .use_item(ItemId::MANGO)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .item_in(ItemSlot::of::<0>())
            .unwrap()
            .sell_price(),
        Some(32)
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);
    assert_eq!(
        s.view(hero)
            .item_in(ItemSlot::of::<0>())
            .unwrap()
            .sell_price(),
        Some(65)
    );

    // Purchase merge preserves active Blood Grenade cooldown.
    s.set_game_time(300);
    s.hero(hero)
        .buy(ItemId::BLOOD_GRENADE)
        .buy(ItemId::BLOOD_GRENADE);
    let throw_at = offset(s.view(hero).pos, 150, 0);
    s.hero(hero)
        .use_item_on(ItemId::BLOOD_GRENADE, throw_at)
        .until_cast();
    assert!(s.view(hero).item_cooldown(ItemId::BLOOD_GRENADE) > 5.s());
    s.hero(hero).buy(ItemId::BLOOD_GRENADE);
    assert_eq!(s.view(hero).item_charges(ItemId::BLOOD_GRENADE), 2);
    assert!(s.view(hero).item_cooldown(ItemId::BLOOD_GRENADE) > 5.s());

    // Foreign-owned and sell-marked stacks are skipped on purchase merge.
    s.hero(ally)
        .buy(ItemId::MANGO)
        .put_item(ItemId::MANGO, hero);
    s.wait_until(3.s(), "hero receives ally Mango", |s| {
        s.view(hero).count_item(ItemId::MANGO) == 2
    });
    s.hero(hero).sell_slot(ItemSlot::of::<0>());
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().owner,
        SlotId::of::<1>()
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).count_item(ItemId::MANGO), 2);

    let own_slot = s
        .view(hero)
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == ItemId::MANGO && st.owner == SlotId::of::<0>())
                .map(|_| ItemSlot::new(i as u8).expect("slot"))
        })
        .unwrap();
    s.hero(hero).at(ARENA_WEST).sell_slot(own_slot);
    assert_eq!(
        s.view(hero).item_in(own_slot).unwrap().selling(),
        Some(true)
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_in(own_slot).unwrap().charges, Some(1));
    assert!(s.player(hero).stash_item_ids().contains(&ItemId::MANGO));
}

#[test]
fn sell_price_pregame_30s_posthorn_10s_odd_halving_and_enemy_redaction() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero).set_gold(5000).buy(ItemId::BOOTS);
    assert_eq!(
        s.view(hero).try_item(ItemId::BOOTS).unwrap().sell_price(),
        Some(500)
    );
    s.advance(39.s());
    assert_eq!(
        s.view(hero).try_item(ItemId::BOOTS).unwrap().sell_price(),
        Some(500)
    );
    s.advance(2.s());
    assert_eq!(
        s.view(hero).try_item(ItemId::BOOTS).unwrap().sell_price(),
        Some(250)
    );
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .try_item(ItemId::BOOTS)
            .unwrap()
            .sell_price(),
        None
    );

    s.start_game();
    s.hero(hero).sell(ItemId::BOOTS).set_gold(10_000);
    assert_eq!(
        s.view(hero).town_portal.as_ref().unwrap().sell_price(),
        None
    );
    s.hero(hero)
        .buy(ItemId::IRON_BRANCH)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .buy(ItemId::TANGO);
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price(),
        Some(55)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price(),
        Some(130)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::TANGO).unwrap().sell_price(),
        Some(90)
    );

    // Merging into old stack at 9.5s does not refresh the 10s window; odd prices floor-halve.
    s.advance(9.5.s());
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price(),
        Some(55)
    );
    s.hero(hero).buy(ItemId::MANGO);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 3);
    s.advance(1.s());
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::IRON_BRANCH)
            .unwrap()
            .sell_price(),
        Some(27)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price(),
        Some(97)
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::TANGO).unwrap().sell_price(),
        Some(45)
    );
    for it in [ItemId::IRON_BRANCH, ItemId::MANGO, ItemId::TANGO] {
        let told = s.view(hero).try_item(it).unwrap().sell_price().unwrap();
        let g0 = s.player(hero).gold();
        s.hero(hero).sell(it);
        assert!((told..=told + 2).contains(&(s.player(hero).gold() - g0)));
    }
}

#[test]
fn sell_price_aegis_gem_window_and_remote_stash_sale() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000).item("item_aegis");
    assert_eq!(
        s.view(hero).try_item("item_aegis").unwrap().sell_price(),
        None
    );

    s.hero(hero)
        .buy(ItemId::GEM_OF_TRUE_SIGHT)
        .move_item_to(ItemId::GEM_OF_TRUE_SIGHT, ItemSlot::of::<3>());
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .sell_price(),
        Some(900)
    );
    let g0 = s.player(hero).gold();
    s.hero(hero).sell(ItemId::GEM_OF_TRUE_SIGHT);
    assert!(s.player(hero).gold() - g0 >= 900 && !s.view(hero).has_item(ItemId::GEM_OF_TRUE_SIGHT));

    s.set_game_time(1200);
    s.hero(hero).buy(ItemId::GEM_OF_TRUE_SIGHT);
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item(ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .sell_price(),
        None
    );
    let gem_slot = s.view(hero).slot_of(ItemId::GEM_OF_TRUE_SIGHT).unwrap();
    s.hero(hero)
        .try_order(Order::Sell { slot: gem_slot })
        .expect_rejected(RejectReason::Unsellable);

    // Stash sells from away at full refund inside 10s.
    s.hero(hero).at(ARENA_WEST).buy(ItemId::BOOTS);
    assert_eq!(
        s.player(hero).stash_slot(0).unwrap().sell_price(),
        Some(500)
    );
    let g1 = s.player(hero).gold();
    s.hero(hero).sell(ItemId::BOOTS);
    assert!(s.player(hero).gold() - g1 >= 500 && s.player(hero).stash_item_ids().is_empty());
}

#[test]
fn away_sale_marks_unmarks_settles_at_shop_and_courier_collects_and_pays_owner() {
    let (mut s, [hero, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(5000),
        Seat::rad(HeroId::LINA).east(100).gold(5000),
    ])
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .at(home)
        .buy(ItemId::BOOTS)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .item("item_aegis")
        .set_pools(100, 10)
        .use_item(ItemId::MANGO)
        .until_cast()
        .at(ARENA_WEST);

    let aegis_slot = s.view(hero).slot_of("item_aegis").unwrap();
    s.hero(hero)
        .try_order(Order::Sell { slot: aegis_slot })
        .expect_rejected(RejectReason::Unsellable);

    let boots_slot = s.view(hero).slot_of(ItemId::BOOTS).unwrap();
    s.hero(hero).sell_slot(boots_slot);
    assert_eq!(
        s.view(hero).item_in(boots_slot).unwrap().selling(),
        Some(true)
    );
    s.hero(hero).sell_slot(boots_slot);
    assert_eq!(
        s.view(hero).item_in(boots_slot).unwrap().selling(),
        Some(false)
    );

    s.hero(hero).sell_slot(boots_slot);
    let unrel0 = s.player(hero).unreliable_gold().unwrap();
    s.hero(hero).at(home);
    s.wait_for_item_gone(hero, ItemId::BOOTS, 1.s());
    assert!(s.player(hero).unreliable_gold().unwrap() >= unrel0 + 250);

    // Empty courier still collects marked Mango and settles at home into unreliable gold.
    s.hero(hero).at(ARENA_WEST);
    let mango_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero).sell_slot(mango_slot);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(arena_east(-120));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item_gone(hero, ItemId::MANGO, 5.s());
    assert!(s.unit_view(cour).has_item(ItemId::MANGO));
    let unrel_pre = s.player(hero).unreliable_gold().unwrap();
    s.unit(cour).at(home);
    s.wait_until(2.s(), "courier settles marked Mango", |s| {
        !s.unit_view(cour).has_item(ItemId::MANGO)
    });
    assert!(s.player(hero).unreliable_gold().unwrap() >= unrel_pre + 32);

    // Non-owner cannot sell; ally courier settling owner's marked Mango pays owner.
    s.hero(hero)
        .at(home)
        .buy(ItemId::MANGO)
        .at(ARENA_WEST)
        .put_item(ItemId::MANGO, ally);
    s.wait_for_item(ally, ItemId::MANGO, 3.s());
    let ally_slot = s.view(ally).slot_of(ItemId::MANGO).unwrap();
    s.hero(ally)
        .try_order(Order::Sell { slot: ally_slot })
        .expect_rejected(RejectReason::NotYourItem);
    s.hero(ally).put_item(ItemId::MANGO, hero);
    s.wait_for_item(hero, ItemId::MANGO, 3.s());
    let hm_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero).sell_slot(hm_slot);
    let ally_cour = s.courier_unit(ally);
    s.unit(ally_cour).at(arena_east(-60));
    s.hero(hero).put_item(ItemId::MANGO, ally_cour);
    s.wait_until(3.s(), "ally courier holds hero Mango", |s| {
        s.unit_view(ally_cour).has_item(ItemId::MANGO)
    });
    let (hg0, ag0, t0) = (s.player(hero).gold(), s.player(ally).gold(), s.game_time());
    s.unit(ally_cour).at(home);
    s.wait_until(2.s(), "ally courier settles hero Mango", |s| {
        !s.unit_view(ally_cour).has_item(ItemId::MANGO)
    });
    // The hero is paid half the Mango's 65 (32); each also gets the passive gold of the ticks
    // that passed at `PASSIVE_GOLD_PER_MINUTE` (phase-shifted by at most one gold).
    let rate = u64::from(s.tick_rate().per_second());
    let ticks = ((s.game_time() - t0).as_nanos() * u128::from(rate) + 500_000_000) / 1_000_000_000;
    let denom = 60 * rate;
    let scaled =
        u64::try_from(ticks).expect("elapsed ticks fit u64") * rules::PASSIVE_GOLD_PER_MINUTE;
    let passive = (scaled / denom) as i32..=scaled.div_ceil(denom) as i32;
    assert!(passive.contains(&(s.player(hero).gold() - hg0 - 32)));
    assert!(passive.contains(&(s.player(ally).gold() - ag0)));
}

#[test]
fn gem_marked_fresh_arriving_stale_stays_unsold_and_cannot_enter_backpack() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .set_gold(20_000)
        .buy(ItemId::GEM_OF_TRUE_SIGHT)
        .at(ARENA_WEST);
    let slot = s.view(hero).slot_of(ItemId::GEM_OF_TRUE_SIGHT).unwrap();
    s.hero(hero).sell_slot(slot);
    assert_eq!(s.view(hero).item_in(slot).unwrap().selling(), Some(true));
    s.advance(11.s());
    s.hero(hero).at(home);
    s.advance(200.ms());
    assert!(s.view(hero).has_item(ItemId::GEM_OF_TRUE_SIGHT));

    // Gem & Rapier cannot land or assemble in backpack when 6 main slots are full.
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.start_game();
    s2.hero(h2).set_gold(30_000);
    for _ in 0..6 {
        s2.hero(h2).buy(ItemId::IRON_BRANCH);
    }
    s2.hero(h2).buy(ItemId::GEM_OF_TRUE_SIGHT);
    assert!(s2.view(h2).backpack_item_ids().is_empty());
    assert!(
        s2.player(h2)
            .stash_item_ids()
            .contains(&ItemId::GEM_OF_TRUE_SIGHT)
    );
    s2.hero(h2).sell(ItemId::GEM_OF_TRUE_SIGHT);
    let sec = s2.secret_shop_pos(Team::Radiant);
    s2.hero(h2).at(sec).buy("item_relic");
    assert!(
        s2.view(h2)
            .backpack_item_ids()
            .contains(&item("item_relic"))
    );
    s2.hero(h2).buy("item_demon_edge");
    assert!(
        !s2.view(h2)
            .backpack_item_ids()
            .contains(&item("item_rapier"))
    );
}

// =============================================================================
// 2. Composite Buy, Ground Drop/Transfer/Pickup, Fog, Errands, Bloodslinger
// =============================================================================

#[test]
fn composite_buy_credits_owned_parts_skips_foreign_marked_and_checks_room() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            Seat::rad(HeroId::SVEN).gold(50_000),
            Seat::rad(HeroId::LINA).gold(50_000),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);

    s.hero(hero).buy(ItemId::BOOTS);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    // Gloves + Belt + recipe left to buy: 900; passive income pays at most one gold in the tick the purchase takes.
    assert!((899..=900).contains(&(g0 - s.player(hero).gold())));
    assert!(s.view(hero).has_item("item_power_treads") && !s.view(hero).has_item(ItemId::BOOTS));

    s.hero(hero).buy(ItemId::BOOTS).buy(ItemId::BOOTS);
    assert_eq!(s.view(hero).count_item(ItemId::BOOTS), 2);
    s.hero(hero).sell(ItemId::BOOTS).sell(ItemId::BOOTS);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    assert!((1399..=1400).contains(&(g1 - s.player(hero).gold())));
    assert_eq!(s.view(hero).count_item("item_power_treads"), 2);
    s.hero(hero)
        .sell("item_power_treads")
        .sell("item_power_treads");

    // Spare parts in stash away still require missing gold, then assemble in stash.
    s.hero(hero).at(ARENA_WEST).buy("item_gloves").set_gold(900);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_power_treads"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    s.hero(hero).set_gold(10_000).buy("item_power_treads");
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&item("item_power_treads"))
    );
    s.hero(hero).sell("item_power_treads");

    // Foreign-owned & sell-marked Boots are not credited.
    s.hero(hero).at(home);
    s.hero(ally)
        .buy(ItemId::BOOTS)
        .put_item(ItemId::BOOTS, hero);
    s.wait_for_item(hero, ItemId::BOOTS, 3.s());
    let g_for = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    assert!((1399..=1400).contains(&(g_for - s.player(hero).gold())));
    assert!(s.view(hero).has_item(ItemId::BOOTS));
    s.hero(hero)
        .sell("item_power_treads")
        .put_item(ItemId::BOOTS, ally);
    s.wait_for_item_gone(hero, ItemId::BOOTS, 3.s());

    s.hero(hero)
        .buy(ItemId::BOOTS)
        .at(ARENA_WEST)
        .sell(ItemId::BOOTS);
    let g_mk = s.player(hero).gold();
    s.hero(hero).buy("item_power_treads");
    assert!((1399..=1400).contains(&(g_mk - s.player(hero).gold())));
    s.hero(hero).sell("item_power_treads").at(home);
    s.wait_for_item_gone(hero, ItemId::BOOTS, 1.s());

    // Composite buy requires room for every missing part before assembly.
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST);
    fill_hero_bag_buying(&mut s, hero, ItemId::IRON_BRANCH);
    fill_stash_buying(&mut s, hero, ItemId::IRON_BRANCH);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_power_treads"),
        })
        .expect_rejected(RejectReason::InventoryFull);
    s.hero(hero)
        .sell_slot(ItemSlot::of::<0>())
        .at(ARENA_WEST)
        .sell_slot(ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"))
        .try_order(Order::Buy {
            item: item("item_power_treads"),
        })
        .expect_rejected(RejectReason::InventoryFull);
}

#[test]
fn bloodslinger_assembly_preserves_extra_blood_grenade_charge() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.hero(hero)
        .set_gold(5000)
        .buy(ItemId::BLOOD_GRENADE)
        .buy(ItemId::BLOOD_GRENADE);
    assert_eq!(s.view(hero).item_charges(ItemId::BLOOD_GRENADE), 2);
    s.hero(hero).buy("item_bloodslinger");
    assert!(s.view(hero).has_item("item_bloodslinger"));
    assert_eq!(s.view(hero).item_charges(ItemId::BLOOD_GRENADE), 1);
}

#[test]
fn ground_drop_pickup_errand_cancel_and_fog_visibility() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(5000).item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::PUDGE).east(3000).gold(5000),
    ])
    .with_fog()
    .build();
    s.start_game();

    let start = s.view(hero).pos;
    let near = offset(start, 80, 0);
    s.hero(hero).drop_item(ItemId::IRON_BRANCH, near);
    let loot_id = s.wait_for_loot(hero, ItemId::IRON_BRANCH, 1.s());
    assert_eq!(s.view(hero).pos, start);
    assert!(
        s.view_of(hero)
            .loot_of(ItemId::IRON_BRANCH)
            .unwrap()
            .pos
            .within(near, Fixed::from_int(10))
    );
    assert!(s.view_of(foe).loot_of(ItemId::IRON_BRANCH).is_none());

    s.hero(hero).take(loot_id);
    s.wait_for_item(hero, ItemId::IRON_BRANCH, 1.s());
    assert_eq!(s.view(hero).pos, start);

    // Far drop walks in and can be cancelled; enemy sees loot in vision but cannot sell it.
    let far = offset(start, 450, 0);
    s.hero(hero).drop_item(ItemId::IRON_BRANCH, far);
    s.advance(150.ms());
    assert!(s.view(hero).has_item(ItemId::IRON_BRANCH));
    s.hero(hero).stop();
    s.advance(300.ms());
    assert!(s.view(hero).has_item(ItemId::IRON_BRANCH));

    s.hero(hero).drop_item(ItemId::IRON_BRANCH, far);
    s.wait_for_loot(hero, ItemId::IRON_BRANCH, 3.s());
    assert!(!s.view(hero).pos.within(start, Fixed::from_int(100)));

    s.hero(foe).at(offset(far, 60, 0));
    let foe_loot = s.loot_id(foe, ItemId::IRON_BRANCH).unwrap();
    s.hero(foe).take(foe_loot);
    s.wait_for_item(foe, ItemId::IRON_BRANCH, 2.s());
    let dire_home = s.fountain_stand_pos(Team::Dire);
    s.hero(foe).at(dire_home);
    let foe_slot = s.view(foe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(foe)
        .try_order(Order::Sell { slot: foe_slot })
        .expect_rejected(RejectReason::NotYourItem);
}

#[test]
fn item_transfer_reach_full_bag_and_backpack_mute_across_ground() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(5000).item(ItemId::BOOTS),
        Seat::dire(HeroId::PUDGE).east(120).gold(5000),
        Seat::rad(HeroId::LINA).east(250).gold(5000),
    ])
    .with_fog()
    .build();
    s.start_game();

    let hpos = s.view(hero).pos;
    s.hero(hero).put_item(ItemId::BOOTS, ally);
    s.wait_for_item(ally, ItemId::BOOTS, 1.s());
    assert_eq!(s.view(hero).pos, hpos);
    assert_eq!(
        s.view(ally).slot_of(ItemId::BOOTS),
        Some(ItemSlot::of::<0>())
    );

    for _ in 0..8 {
        s.hero(ally).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(ally).items.iter().flatten().count(), 9);
    s.hero(hero)
        .item("item_gloves")
        .put_item("item_gloves", ally);
    s.advance(500.ms());
    assert!(s.view(hero).has_item("item_gloves"));

    // 6s backpack mute is redacted from enemy view and persists across ground drop/pickup.
    s.hero(hero)
        .backpack("item_gloves", 0)
        .unbackpack("item_gloves", 0);
    assert!(s.view(hero).item_mute("item_gloves") > 5.5.s());
    assert_eq!(
        s.view_of(foe)
            .seat_hero(hero)
            .unwrap()
            .item_mute("item_gloves"),
        Duration::ZERO
    );
    s.hero(hero).drop_item("item_gloves", arena_east(40));
    let gl_loot = s.wait_for_loot(hero, "item_gloves", 1.s());
    s.hero(hero).take(gl_loot);
    s.wait_for_item(hero, "item_gloves", 1.s());
    assert!(s.view(hero).item_mute("item_gloves") > 4.s());
    s.wait_for_item_unmuted(hero, "item_gloves", 6.5.s());
    assert_eq!(s.view(hero).item_mute("item_gloves"), Duration::ZERO);
}

#[test]
fn stash_to_bag_and_backpack_swaps_and_catalogue_buy_smoke() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .at(ARENA_WEST)
        .set_gold(50_000)
        .buy(ItemId::BOOTS)
        .buy("item_gloves");
    assert_eq!(
        s.player(hero).stash_item_ids(),
        vec![ItemId::BOOTS, item("item_gloves")]
    );
    s.hero(hero)
        .at(home)
        .move_item(
            ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"),
            ItemSlot::of::<0>(),
        )
        .move_item(
            ItemSlot::new(HERO_ITEM_SLOTS as u8 + 1).expect("slot"),
            ItemSlot::of::<6>(),
        );
    assert_eq!(
        s.view(hero).slot_of(ItemId::BOOTS),
        Some(ItemSlot::of::<0>())
    );
    assert_eq!(
        s.view(hero).slot_of("item_gloves"),
        Some(ItemSlot::of::<6>())
    );

    s.set_game_time(20 * 60);
    s.hero(hero).set_gold(1_000_000);
    for id in 0..ITEMS.len() as u16 {
        s.hero(hero)
            .try_order(Order::Buy { item: ItemId(id) })
            .allow_rejected();
    }
}

// =============================================================================
// 3. Dead Shop & Dead Purchases
// =============================================================================

#[test]
fn dead_purchases_enter_kit_survive_respawn_combine_overflow_and_refuse_secret_shop() {
    let (mut s, hero, foe) = dead_shop_arena();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST);
    s.hero(hero).at(home).buy(ItemId::BOOTS).buy(ItemId::MANGO);
    fill_stash_buying(&mut s, hero, ItemId::IRON_BRANCH);
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());
    assert!(!s.player(hero).respawn_left.is_zero());

    // Dead purchase enters kit (even with full stash) and assembles Boots -> Treads; refuses Secret Shop.
    s.hero(hero).buy("item_power_treads");
    assert!(
        s.player(hero)
            .kit()
            .unwrap()
            .items
            .iter()
            .flatten()
            .any(|v| v.id == item("item_power_treads"))
    );
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_demon_edge"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Merging dead Mango into pre-death stack keeps it unsellable; enemy sees no kit.
    let mango_slot = s
        .player(hero)
        .kit()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == ItemId::MANGO)
                .map(|_| ItemSlot::new(i as u8).expect("slot"))
        })
        .unwrap();
    assert!(!s.player(hero).dead_slot_sellable(mango_slot));
    s.hero(hero).buy(ItemId::MANGO);
    assert!(!s.player(hero).dead_slot_sellable(mango_slot));
    assert!(s.view_of(foe).seat_player(hero).unwrap().kit().is_none());
    s.hero(hero)
        .try_order(Order::Sell { slot: mango_slot })
        .expect_rejected(RejectReason::HeroDead);

    // Post-death inventory item & dead-bought TP scroll (mixed free+paid stack) refund while dead.
    s.hero(hero).buy("item_gloves");
    let gloves_slot = s
        .player(hero)
        .kit()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == item("item_gloves"))
                .map(|_| ItemSlot::new(i as u8).expect("slot"))
        })
        .unwrap();
    assert!(s.player(hero).dead_slot_sellable(gloves_slot));
    let g0 = s.player(hero).gold();
    s.hero(hero).sell_slot(gloves_slot);
    assert!(s.player(hero).gold() - g0 >= 450);

    s.hero(hero).buy(ItemId::TOWN_PORTAL_SCROLL);
    assert!(s.player(hero).dead_slot_sellable(ItemSlot::TOWN_PORTAL));
    let g_tp0 = s.player(hero).gold();
    s.hero(hero).sell_slot(ItemSlot::TOWN_PORTAL);
    assert!(s.player(hero).gold() - g_tp0 >= 100);

    // Pre-death stash unsellable; full dead bag + full stash rejects further buys.
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"),
        })
        .expect_rejected(RejectReason::HeroDead);
    while s
        .player(hero)
        .kit()
        .unwrap()
        .items
        .iter()
        .any(Option::is_none)
    {
        s.hero(hero).buy("item_quarterstaff");
    }
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_quarterstaff"),
        })
        .expect_rejected(RejectReason::InventoryFull);

    // Dead hero swap survives respawn; pre-death Mango drops to half price.
    let swap_dst = ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot");
    let bag0 = s.player(hero).kit().unwrap().items[0].unwrap().id;
    let st0 = s.player(hero).stash_slot(0).unwrap().id;
    s.hero(hero)
        .move_item(ItemSlot::of::<0>(), swap_dst)
        .respawn();
    s.wait_for_respawn(hero, 1.s());
    assert_eq!(s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().id, st0);
    assert_eq!(s.player(hero).stash_slot(0).unwrap().id, bag0);
    assert!(
        s.view(hero).has_item("item_power_treads")
            || s.player(hero)
                .stash_item_ids()
                .contains(&item("item_power_treads"))
    );
    assert_eq!(
        s.view(hero).try_item(ItemId::MANGO).unwrap().sell_price(),
        Some(65)
    );
}

#[test]
fn dead_seat_blocks_selling_pre_death_stash_and_courier_cargo() {
    let (mut s, hero, foe) = dead_shop_arena();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero)
        .at(home)
        .buy("item_gloves")
        .buy(ItemId::BELT)
        .put_item(ItemId::BELT, cour);
    s.wait_until(2.s(), "courier holds Belt", |s| {
        s.unit_view(cour).has_item(ItemId::BELT)
    });
    s.hero(hero).at(ARENA_WEST).buy(ItemId::BOOTS);
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());

    s.unit(cour).at(home);
    let cour_belt = s.unit_view(cour).slot_of(ItemId::BELT).unwrap();
    s.unit(cour)
        .try_order(Order::Sell { slot: cour_belt })
        .expect_rejected(RejectReason::HeroDead);

    let gl_slot = s
        .player(hero)
        .kit()
        .unwrap()
        .items
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            v.filter(|st| st.id == item("item_gloves"))
                .map(|_| ItemSlot::new(i as u8).expect("slot"))
        })
        .unwrap();
    let empty_stash = ItemSlot::new(HERO_ITEM_SLOTS as u8 + 1).expect("slot");
    s.hero(hero)
        .move_item(gl_slot, empty_stash)
        .try_order(Order::Sell { slot: empty_stash })
        .expect_rejected(RejectReason::HeroDead);

    s.unit(cour).at(home);
    s.advance(200.ms());
    assert!(s.unit_view(cour).has_item(ItemId::BELT));
}

#[test]
fn dead_seat_unmarks_pre_fall_cargo_sells_post_fall_and_protects_second_death() {
    let (mut s, hero, foe) = dead_shop_arena();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.hero(hero)
        .at(home)
        .buy(ItemId::BELT)
        .put_item(ItemId::BELT, cour);
    s.wait_until(2.s(), "courier holds Belt", |s| {
        s.unit_view(cour).has_item(ItemId::BELT)
    });
    s.unit(cour).at(ARENA_WEST);
    let c_belt = s.unit_view(cour).slot_of(ItemId::BELT).unwrap();
    s.unit(cour).sell_slot(c_belt);
    assert_eq!(
        s.unit_view(cour).try_item(ItemId::BELT).unwrap().selling(),
        Some(true)
    );

    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());
    s.unit(cour).at(home);
    s.advance(200.ms());
    assert!(s.unit_view(cour).has_item(ItemId::BELT));
    assert_eq!(
        s.unit_view(cour).try_item(ItemId::BELT).unwrap().selling(),
        Some(false)
    );

    // Post-death buy overflowing to stash can be taken & sold by courier while hero is dead.
    for _ in 0..9 {
        s.hero(hero).buy(ItemId::IRON_BRANCH);
    }
    s.hero(hero).buy("item_robe");
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier takes post-death Robe", |s| {
        s.unit_view(cour).has_item("item_robe")
    });
    let g0 = s.player(hero).gold();
    let robe_slot = s.unit_view(cour).slot_of("item_robe").unwrap();
    s.unit(cour).sell_slot(robe_slot);
    assert!(!s.unit_view(cour).has_item("item_robe") && s.player(hero).gold() - g0 >= 450);

    // Respawn allows selling pre-fall Belt; second death protects newly bought cargo.
    s.hero(hero).respawn();
    s.wait_for_respawn(hero, 1.s());
    if !s.unit_view(cour).has_item(ItemId::BELT) {
        s.courier_cast(hero, AbilityId::TAKE_STASH);
        s.wait_until(2.s(), "courier retakes Belt", |s| {
            s.unit_view(cour).has_item(ItemId::BELT)
        });
    }
    let c_belt2 = s.unit_view(cour).slot_of(ItemId::BELT).unwrap();
    s.unit(cour).sell_slot(c_belt2);
    assert!(!s.unit_view(cour).has_item(ItemId::BELT));

    s.hero(hero)
        .sell_slot(ItemSlot::of::<0>())
        .buy(ItemId::BAND)
        .put_item(ItemId::BAND, cour);
    s.wait_until(2.s(), "courier holds Band", |s| {
        s.unit_view(cour).has_item(ItemId::BAND)
    });
    s.unit(cour).at(ARENA_WEST);
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());
    s.unit(cour).at(home);
    let band_slot = s.unit_view(cour).slot_of(ItemId::BAND).unwrap();
    s.unit(cour)
        .try_order(Order::Sell { slot: band_slot })
        .expect_rejected(RejectReason::HeroDead);
}

// =============================================================================
// 4. Enemy Base Shop & Secret Shop
// =============================================================================

#[test]
fn enemy_base_shop_buys_sells_settles_assembles_reaches_stash_and_rejects_free_tp() {
    let (mut s, [rad, dire]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let (rad_f, dire_f, sec) = (
        s.fountain_stand_pos(Team::Radiant),
        s.fountain_stand_pos(Team::Dire),
        s.secret_shop_pos(Team::Radiant),
    );
    s.hero(rad).invulnerable(true).set_gold(20_000);
    s.hero(dire).invulnerable(true).set_gold(20_000);

    s.hero(rad)
        .at(rad_f)
        .buy("item_gloves")
        .at(ARENA_WEST)
        .buy(ItemId::BOOTS)
        .at(sec)
        .try_order(Order::Swap {
            from: ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"),
            to: ItemSlot::of::<3>(),
        })
        .expect_rejected(RejectReason::NotAtShop);

    s.hero(rad).at(ARENA_WEST).sell("item_gloves");
    let g0 = s.player(rad).gold();
    s.hero(rad).at(dire_f);
    s.wait_for_item_gone(rad, "item_gloves", 1.s());
    assert!(s.player(rad).gold() - g0 >= 225);

    s.hero(rad).buy(ItemId::IRON_BRANCH);
    assert!(s.view(rad).has_item(ItemId::IRON_BRANCH));
    let g1 = s.player(rad).gold();
    s.hero(rad).sell(ItemId::IRON_BRANCH);
    assert!(!s.view(rad).has_item(ItemId::IRON_BRANCH) && s.player(rad).gold() - g1 >= 55);

    // Enemy base shop accesses own stash & assembles Power Treads; rejects free TP sale.
    s.hero(rad).buy("item_gloves").buy(ItemId::BELT);
    assert!(s.view(rad).has_item("item_power_treads"));
    assert!(s.player(rad).stash_item_ids().is_empty());
    s.hero(rad)
        .try_order(Order::Sell {
            slot: ItemSlot::TOWN_PORTAL,
        })
        .expect_rejected(RejectReason::Unsellable);

    s.hero(dire).at(rad_f).buy(ItemId::BOOTS);
    assert!(s.view(dire).has_item(ItemId::BOOTS));
}

#[test]
fn secret_shop_hero_and_courier_purchases_and_overflow() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let (home, sec, cour) = (
        s.fountain_stand_pos(Team::Radiant),
        s.secret_shop_pos(Team::Radiant),
        s.courier_unit(hero),
    );
    s.hero(hero)
        .set_gold(50_000)
        .try_order(Order::Buy {
            item: item("item_demon_edge"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    s.hero(hero).at(sec).buy("item_demon_edge");
    assert!(s.view(hero).has_item("item_demon_edge"));

    s.hero(hero).at(home);
    s.unit(cour).at(sec);
    s.hero(hero).buy("item_energy_booster");
    assert!(s.unit_view(cour).has_item("item_energy_booster"));
    for _ in 0..8 {
        s.hero(hero).buy("item_point_booster");
    }
    assert_eq!(s.unit_view(cour).items.iter().flatten().count(), 9);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_point_booster"),
        })
        .expect_rejected(RejectReason::InventoryFull);

    // Full hero at secret shop routes purchase to courier at same shop.
    let (mut s2, [h2, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.start_game();
    let (sec2, c2) = (s2.secret_shop_pos(Team::Radiant), s2.courier_unit(h2));
    fill_hero_bag_buying(&mut s2, h2, ItemId::IRON_BRANCH);
    s2.hero(h2).at(sec2);
    s2.unit(c2).at(sec2);
    s2.hero(h2).buy("item_demon_edge");
    assert!(s2.unit_view(c2).has_item("item_demon_edge"));
}

#[test]
fn demo_universal_shop_sells_secret_components_at_base() {
    let (mut demo, [dh]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .no_creeps()
        .seats([Seat::rad(HeroId::SVEN).gold(20_000)])
        .build();
    demo.hero(dh).buy("item_demon_edge");
    assert!(demo.view(dh).has_item("item_demon_edge"));
}

// =============================================================================
// 5. Purchase Rules & Stacking Parity
// =============================================================================

#[test]
fn client_sold_items_matches_wire_statics_and_server_admission() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.set_game_time(20 * 60);
    s.hero(hero).set_gold(1_000_000);
    let listed: BTreeSet<u16> = sold_items(Catalogue::FULL).map(|i| i.0).collect();
    assert!(listed.contains(&item("item_demon_edge").0));
    assert!(!listed.contains(&item("item_ward_dispenser").0));
    assert!(
        s.server_admission(
            hero,
            None,
            Order::Buy {
                item: item("item_demon_edge"),
            },
            dotaoss_proto::QueueMode::Now,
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
    let (sec, cour) = (s.secret_shop_pos(Team::Radiant), s.courier_unit(hero));
    s.unit(cour).at(sec);
    let accepted: BTreeSet<u16> = (0..ITEMS.len() as u16)
        .filter(|&id| {
            s.server_admission(
                hero,
                None,
                Order::Buy { item: ItemId(id) },
                dotaoss_proto::QueueMode::Now,
            )
            .is_ok()
        })
        .collect();
    assert_eq!(listed, accepted);
}

#[test]
fn client_purchase_fits_matches_server_across_storage_states() {
    let qb = ItemId::QUELLING_BLADE;
    let salve = ItemId::HEALING_SALVE;
    let states = [
        ("free at shop", true, None, None),
        ("full bag free stash", true, Some(qb), None),
        ("full bag full stash", true, Some(qb), Some(qb)),
        ("away free stash", false, None, None),
        ("away full stash", false, None, Some(qb)),
        ("salves everywhere", true, Some(salve), Some(salve)),
        ("away salve stash", false, None, Some(salve)),
    ];
    for (name, home, bag, stash) in states {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        let c = srv.courier_unit(h);
        srv.unit(c).at(ARENA_WEST);
        if let Some(b) = bag {
            srv.hero(h).item(b);
            for _ in 0..8 {
                srv.hero(h).item(if b == salve { qb } else { b });
            }
        }
        if let Some(st) = stash {
            let saved = srv.view(h).pos;
            srv.hero(h).at(ARENA_WEST).set_gold(500_000).buy(st);
            for _ in 0..5 {
                srv.hero(h).buy(if st == salve { qb } else { st });
            }
            srv.hero(h).at(saved);
        }
        if !home {
            srv.hero(h).at(ARENA_WEST);
        }
        srv.hero(h).set_gold(1_000_000);
        let view = srv.view_of(h);
        let player = view.seat_player(h).unwrap();
        let statics = srv.session(h).statics();
        let diff: Vec<_> = (0..ITEMS.len() as u16)
            .filter_map(|id| {
                let it = ItemId(id);
                let fits = purchase_fits(view.as_view(), player.as_view(), statics, it);
                let ok = srv
                    .server_admission(
                        h,
                        None,
                        Order::Buy { item: it },
                        dotaoss_proto::QueueMode::Now,
                    )
                    .is_ok();
                (fits != ok).then_some((id, fits, ok))
            })
            .collect();
        assert!(diff.is_empty(), "{name}: {diff:?}");

        if name == "full bag full stash" {
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: ItemId::TOWN_PORTAL_SCROLL
                    },
                    dotaoss_proto::QueueMode::Now
                )
                .is_ok()
            );
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: ItemId::BOOTS
                    },
                    dotaoss_proto::QueueMode::Now
                )
                .is_err()
            );
        }
        if name == "salves everywhere" {
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy { item: salve },
                    dotaoss_proto::QueueMode::Now
                )
                .is_ok()
            );
            assert!(
                srv.server_admission(
                    h,
                    None,
                    Order::Buy {
                        item: item("item_clarity")
                    },
                    dotaoss_proto::QueueMode::Now
                )
                .is_err()
            );
        }
    }
}

#[test]
fn announced_home_shop_geometry_matches_server_execution() {
    for (map_id, preset) in [
        (MapId(0), RulePreset::Default),
        (MapId(1), RulePreset::Default),
        (MapId(0), RulePreset::SoloMid),
    ] {
        for team in [Team::Radiant, Team::Dire] {
            let (mut srv, [h]) = TestServer::builder()
                .map(map_id)
                .preset(preset)
                .no_creeps()
                .keep_fountain_linger()
                .seats([Seat::new(team, HeroId::SVEN).gold(10_000)])
                .build();
            let home = srv.fountain_pos(team);
            let dir = if team == Team::Radiant { 1 } else { -1 };
            let cour = srv.courier_unit(h);
            for dist in [450, rules::SHOP_RANGE, rules::SHOP_RANGE + 1] {
                let target = offset(home, dir * dist, 0);
                let far = offset(home, dir * (rules::SHOP_RANGE + 500), 0);
                srv.unit(cour).at(far);
                srv.hero(h).at(target);
                let view = srv.view_of(h);
                let in_shop = purchase_context(
                    view.as_view(),
                    view.seat_player(h).unwrap().as_view(),
                    srv.session(h).statics(),
                )
                .hero
                .unwrap()
                .shops
                .base;
                srv.hero(h).buy(ItemId::IRON_BRANCH);
                assert_eq!(srv.view(h).has_item(ItemId::IRON_BRANCH), in_shop);
                srv.hero(h).sell(ItemId::IRON_BRANCH);

                srv.hero(h).at(far);
                srv.unit(cour).at(target);
                let view2 = srv.view_of(h);
                let cour_in_shop = purchase_context(
                    view2.as_view(),
                    view2.seat_player(h).unwrap().as_view(),
                    srv.session(h).statics(),
                )
                .courier
                .unwrap()
                .shops
                .base;
                assert_eq!(cour_in_shop, in_shop);
            }
        }
    }
}

#[test]
fn empty_split_recipe_rejected_as_nothing_to_buy() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.hero(hero)
        .set_gold(10_000)
        .buy(ItemId::BOOTS)
        .at(ARENA_WEST)
        .buy("item_gloves")
        .buy(ItemId::BELT);
    let g0 = s.player(hero).gold();
    let mark = s.checkpoint();
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_power_treads"),
        })
        .expect_rejected(RejectReason::NothingToBuy);
    assert_eq!(s.player(hero).gold(), g0);
    s.events_for(hero)
        .since(mark)
        .assert_never("ItemBought on empty split recipe", |e| {
            matches!(e, EventKind::ItemBought { .. })
        });
}

#[test]
fn stacking_catalogue_stackable_vs_non_stackable_items() {
    let stackable = [
        ItemId::TANGO,
        ItemId::HEALING_SALVE,
        item("item_clarity"),
        ItemId::MANGO,
        ItemId::BLOOD_GRENADE,
        ItemId::OBSERVER_WARD,
        ItemId::SENTRY_WARD,
        item("item_smoke_of_deceit"),
        ItemId::DUST_OF_APPEARANCE,
        ItemId::TOWN_PORTAL_SCROLL,
    ];
    for it in stackable {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        srv.hero(h).set_gold(10_000).buy(it).buy(it);
        assert_eq!(srv.view(h).count_item(it), 1, "{it:?} should stack");
    }
    let non_stackable = [
        ItemId::IRON_BRANCH,
        item("item_faerie_fire"),
        ItemId::BOOTS,
        ItemId::INFUSED_RAINDROP,
    ];
    for it in non_stackable {
        let (mut srv, [h, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
        srv.start_game();
        srv.set_game_time(20 * 60);
        srv.hero(h).set_gold(10_000).buy(it);
        if it == ItemId::INFUSED_RAINDROP {
            srv.advance(1.5.s());
        }
        srv.hero(h).buy(it);
        assert_eq!(srv.view(h).count_item(it), 2, "{it:?} must not stack");
    }
}

#[test]
fn tactical_phase_multi_item_buy_queue_fills_bag_in_order() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero).set_gold(600);
    let queue = [
        ItemId::TANGO,
        ItemId::IRON_BRANCH,
        ItemId::IRON_BRANCH,
        ItemId::CIRCLET,
    ];
    let orders: Vec<_> = queue
        .iter()
        .map(|&it| IssuedOrder::hero(Order::Buy { item: it }))
        .collect();
    s.step_issued(hero, &orders);
    assert_eq!(s.view(hero).bag_item_ids(), queue);
}

// =============================================================================
// 6. Ordered Same-Tick Inventory Transactions & Eject From Stash
// =============================================================================

#[test]
fn same_tick_swaps_duplicate_sell_and_gold_double_spend_rejection() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::LINA);
    s.start_game();
    s.hero(hero)
        .set_gold(5000)
        .buy(ItemId::BOOTS)
        .buy("item_gloves");

    // Dependent same-tick swaps: 0 -> 2 -> 4.
    s.step_issued(
        hero,
        &[
            IssuedOrder::hero(Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<2>(),
            }),
            IssuedOrder::hero(Order::Swap {
                from: ItemSlot::of::<2>(),
                to: ItemSlot::of::<4>(),
            }),
        ],
    );
    assert_eq!(
        s.view(hero).slot_of(ItemId::BOOTS),
        Some(ItemSlot::of::<4>())
    );

    // Duplicate sell in same tick fails on updated bag.
    let o1 = s.issue(
        hero,
        IssuedOrder::hero(Order::Sell {
            slot: ItemSlot::of::<4>(),
        }),
    );
    let o2 = s.issue(
        hero,
        IssuedOrder::hero(Order::Sell {
            slot: ItemSlot::of::<4>(),
        }),
    );
    assert_eq!(
        s.step_orders_raw(&[&[o1, o2], &[]])[0],
        vec![RejectReason::EmptySlot]
    );

    // Deferred validation rejects foreign unit and empty slot (out-of-range slots fail decode).
    assert_eq!(ItemSlot::new(99), None);
    let foe_id = s.entity_of(hero, foe).unwrap();
    let bad_unit = s.issue(
        hero,
        IssuedOrder::unit(
            Some(foe_id),
            Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<1>(),
            },
        ),
    );
    let bad_slot = s.issue(
        hero,
        IssuedOrder::hero(Order::Swap {
            from: ItemSlot::of::<6>(),
            to: ItemSlot::of::<0>(),
        }),
    );
    assert_eq!(
        s.step_orders_raw(&[&[bad_unit, bad_slot], &[]])[0],
        vec![RejectReason::NotYourUnit, RejectReason::EmptySlot]
    );

    // Same-tick double buy cannot spend same gold twice.
    s.hero(hero).set_gold(500);
    let b1 = s.issue(
        hero,
        IssuedOrder::hero(Order::Buy {
            item: ItemId::BOOTS,
        }),
    );
    let b2 = s.issue(
        hero,
        IssuedOrder::hero(Order::Buy {
            item: ItemId::BOOTS,
        }),
    );
    assert_eq!(
        s.step_orders_raw(&[&[b1, b2], &[]])[0],
        vec![RejectReason::NotEnoughGold]
    );
    assert_eq!(s.view(hero).count_item(ItemId::BOOTS), 1);
}

#[test]
fn same_tick_buy_use_mana_scaling_swap_drop_and_learn_cast() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(500).set_pools(100, 10);
    let mp0 = s.view(hero).mana;
    s.step_issued(
        hero,
        &[
            IssuedOrder::hero(Order::Buy {
                item: ItemId::MANGO,
            }),
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            }),
        ],
    );
    assert!(s.view(hero).mana > mp0 + 80);

    // Same-tick Staff of Wizardry scales current mana above Storm Bolt cost.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .learn(AbilityId::STORM_BOLT, 1)
        .set_gold(5000)
        .set_pools(100, 35)
        .at(home);
    s.hero(foe).at(offset(home, 300, 0));
    let foe_ent = s.entity_of(hero, foe).unwrap();
    let m_cast = s.checkpoint();
    s.step_issued(
        hero,
        &[
            IssuedOrder::hero(Order::Buy {
                item: item("item_staff_of_wizardry"),
            }),
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(foe_ent),
            }),
        ],
    );
    s.wait_until(2.s(), "Storm Bolt casts after same-tick Int buy", |s| {
        s.events_for(hero)
            .since(m_cast)
            .casts()
            .by_seat(hero)
            .ability(AbilityId::STORM_BOLT)
            .any()
    });

    // Same-tick swap + drop uses updated slot.
    let drop_at = offset(s.view(hero).pos, 50, 0);
    s.step_issued(
        hero,
        &[
            IssuedOrder::hero(Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<3>(),
            }),
            IssuedOrder::hero(Order::Put {
                slot: ItemSlot::of::<3>(),
                target: dotaoss_proto::PutTarget::Pos(drop_at),
            }),
        ],
    );
    s.wait_for_loot(hero, "item_staff_of_wizardry", 1.s());

    // Same-tick learn + cast succeeds.
    s.hero(hero).level(2).refresh();
    let m_w = s.checkpoint();
    s.step_issued(
        hero,
        &[
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<2>(),
            }),
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<2>(),
                target: Target::None,
            }),
        ],
    );
    s.wait_until(2.s(), "Warcry casts after same-tick learn", |s| {
        s.events_for(hero).since(m_w).casts().by_seat(hero).any()
    });
}

#[test]
fn eject_from_stash_drops_item_at_home_fountain_from_afar() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::LINA);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .at(ARENA_WEST)
        .set_gold(5000)
        .buy(ItemId::BOOTS);
    assert!(s.player(hero).stash_item_ids().contains(&ItemId::BOOTS));
    s.hero(hero)
        .eject_from_stash(ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"));
    assert!(s.player(hero).stash_item_ids().is_empty());
    let loot = s.view_of(hero).loot_of(ItemId::BOOTS).unwrap();
    assert!(loot.pos.within(home, Fixed::from_int(350)));
}

// =============================================================================
// 7. Flagbearer Gold & Death Award Privacy
// =============================================================================

#[test]
fn flagbearer_player_kill_pays_bounty_and_ally_bonus_and_hides_from_enemy() {
    let (mut s, [killer, dire, ally], flag_id, dire_flag_id, flag_pos) = setup_flagbearer();
    s.hero(killer)
        .at(offset(flag_pos, -100, 0))
        .items(&[ItemId::RAPIER, ItemId::RAPIER]);
    s.hero(ally).at(offset(flag_pos, -800, 0)).hold();
    let (gk0, ga0, gd0, lh0) = (
        s.player(killer).gold(),
        s.player(ally).gold(),
        s.player(dire).gold(),
        s.player(killer).creep_score().unwrap().last_hits,
    );
    let mark = s.checkpoint();
    s.hero(killer).attack(flag_id);
    s.wait_until(5.s(), "killer slays Flagbearer", |s| {
        s.events_for(killer)
            .since(mark)
            .deaths()
            .of_unit(flag_id)
            .any()
    });

    assert!(
        s.events_for(killer)
            .since(mark)
            .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == flag_id))
            .is_some()
    );
    let payments: Vec<_> = s
        .events_for(killer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                to,
                team,
                payment: Payment::Gold { amount, gross, why },
                from,
            } if from == Some(flag_id) => Some((to, team, why, amount, gross)),
            _ => None,
        })
        .collect();
    let kill_award = payments
        .iter()
        .find(|&&(to, _, why, _, _)| to == SlotId::of::<0>() && why == GoldWhy::KillBounty)
        .copied()
        .unwrap();
    let bonus_k = payments
        .iter()
        .find(|&&(to, _, why, _, _)| to == SlotId::of::<0>() && why == GoldWhy::FlagbearerBonus)
        .copied()
        .unwrap();
    let bonus_a = payments
        .iter()
        .find(|&&(to, _, why, _, _)| to == SlotId::of::<2>() && why == GoldWhy::FlagbearerBonus)
        .copied()
        .unwrap();
    assert_eq!(bonus_k.3, bonus_a.3);
    // Melee flagbearer bounty drawn from 34..=39; the bonus is 10 plus a draw of its own from the
    // same range, made as the flagbearer spawned.
    assert!((34..=39).contains(&kill_award.3));
    assert!((44..=49).contains(&bonus_k.3));
    let total = kill_award.3 + bonus_k.3;
    assert_eq!(
        bonus_a,
        (
            SlotId::of::<2>(),
            Team::Radiant,
            GoldWhy::FlagbearerBonus,
            bonus_k.3,
            bonus_k.3,
        )
    );
    assert_eq!(s.player(killer).creep_score().unwrap().last_hits, lh0 + 1);
    assert!(s.player(killer).gold() - gk0 >= total);
    assert!(s.player(ally).gold() - ga0 >= bonus_a.3);
    assert!(s.player(dire).gold() - gd0 <= 5);

    assert!(
        s.events_for(dire)
            .since(mark)
            .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == dire_flag_id))
            .is_some()
    );
    assert!(s.events_for(dire).since(mark).all().all(|e| !matches!(
        e.kind,
        EventKind::Paid { from: Some(u), .. } if u == dire_flag_id
    )));
}

#[test]
fn flagbearer_lane_creep_kill_grants_zero_bonus_and_hides_from_enemy() {
    let (mut s, [killer, dire, ally], flag_id, dire_flag_id, pos) = setup_flagbearer();
    s.hero(killer).at(offset(pos, -950, 0)).hold();
    s.hero(ally).at(offset(pos, -1050, 0)).hold();
    s.hero(killer).damage_on(flag_id, 500, DamageKind::Pure);
    let mark = s.checkpoint();
    s.create_creeps(killer, false, offset(pos, -60, 0));
    s.wait_until(10.s(), "Radiant creep kills Flagbearer", |s| {
        s.events_for(killer)
            .since(mark)
            .deaths()
            .of_unit(flag_id)
            .any()
    });
    assert!(
        s.events_for(killer)
            .since(mark)
            .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == flag_id))
            .is_some()
    );
    assert!(s.events_for(killer).since(mark).all().all(|e| !matches!(
        e.kind,
        EventKind::Paid {
            payment: Payment::Gold {
                why: GoldWhy::FlagbearerBonus | GoldWhy::KillBounty,
                ..
            },
            from: Some(u),
            ..
        } if u == flag_id
    )));
    assert!(
        s.events_for(dire)
            .since(mark)
            .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == dire_flag_id))
            .is_some()
    );
    assert!(s.events_for(dire).since(mark).all().all(|e| !matches!(
        e.kind,
        EventKind::Paid { from: Some(u), .. } if u == dire_flag_id
    )));
}

// =============================================================================
// 8. Targeted Shop Regressions (Trigger Polygon, Stock, Mark-on-Death, Shareability, Raindrop, Cheese/Hex)
// =============================================================================

#[test]
fn home_shop_trigger_polygon_stock_refund_pregame_grace_and_stock_timer() {
    let front = Vec2::from_ints(3000, 2800);
    assert!(DOTA_HOME_SHOPS.iter().any(|z| z.contains(front)));
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).at(front).gold(5000),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    s.hero(axe).buy(ItemId::IRON_BRANCH);
    assert!(s.view(axe).has_item(ItemId::IRON_BRANCH));

    let obs = ItemId::OBSERVER_WARD;
    assert_eq!(s.view_of(axe).stock_of(Team::Radiant, obs).unwrap().left, 2);
    s.hero(axe).buy(obs);
    assert_eq!(s.view_of(axe).stock_of(Team::Radiant, obs).unwrap().left, 1);
    s.hero(axe).sell(obs);
    assert_eq!(s.view_of(axe).stock_of(Team::Radiant, obs).unwrap().left, 2);

    let g0 = s.player(axe).gold();
    s.hero(axe).buy(ItemId::BOOTS);
    assert_eq!(g0 - s.player(axe).gold(), 500);
    s.advance(12.s());
    let g1 = s.player(axe).gold();
    s.hero(axe).sell(ItemId::BOOTS);
    assert_eq!(s.player(axe).gold() - g1, 500);

    s.start_game();
    s.set_game_time(190);
    s.advance(100.ms());
    assert!(
        s.view_of(axe)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .map_or(0, |st| st.left)
            >= 1
    );
    assert!(item_by_key("item_recipe_revenants_brooch").is_none());
}

#[test]
fn mark_for_sell_survives_death_and_auto_sells_on_respawn() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let slot = s.view(axe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(axe).sell_slot(slot);
    assert_eq!(s.view(axe).item_in(slot).unwrap().selling(), Some(true));
    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, 1.s());
    s.hero(axe).respawn();
    s.advance(150.ms());
    assert!(!s.view(axe).has_item(ItemId::IRON_BRANCH));
}

#[test]
fn item_shareability_and_ally_cannot_attack_dropped_item() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items(["item_horn_of_battle_greater", "item_clarity", "item_boots"]),
        Seat::rad(HeroId::SVEN).east(90),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    s.hero(axe).put_item("item_horn_of_battle_greater", sven);
    s.wait_for_item(sven, "item_horn_of_battle_greater", 1.s());
    s.hero(sven)
        .try_use_item("item_horn_of_battle_greater")
        .expect_accepted();

    s.hero(axe).put_item("item_clarity", sven);
    s.wait_for_item(sven, "item_clarity", 1.s());
    s.hero(sven)
        .try_use_item_on("item_clarity", sven)
        .expect_any_rejected();

    s.hero(axe).drop_item(ItemId::BOOTS, arena_east(40));
    let loot_id = s.wait_for_loot(sven, ItemId::BOOTS, 1.s());
    s.hero(sven)
        .try_order(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(loot_id),
        })
        .expect_any_rejected();
    assert!(s.view_of(axe).loot_of(ItemId::BOOTS).is_some());
}

#[test]
fn partially_used_infused_raindrop_sells_for_proportional_gold() {
    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .gold(2000)
            .item(ItemId::INFUSED_RAINDROP),
        Seat::dire(HeroId::LINA)
            .at(ARENA_EAST)
            .level(7)
            .learn(AbilityId::DRAGON_SLAVE, 4),
    ])
    .build();
    let home = offset(map_of(DOTA_ID).fountains[0], 500, 500);
    for _ in 0..5 {
        s.hero(lina).refresh().cast_on(AbilityId::DRAGON_SLAVE, axe);
        s.advance(8.s());
    }
    assert_eq!(s.view(axe).item_charges(ItemId::INFUSED_RAINDROP), 1);
    s.hero(axe).at(home);
    let g0 = s.player(axe).gold();
    s.hero(axe).sell(ItemId::INFUSED_RAINDROP);
    assert_eq!(s.player(axe).gold() - g0, 18);
}

#[test]
fn dropped_cheese_exits_net_worth_and_hexed_hero_cannot_drop_items() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items(["item_branches", "item_cheese"]),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(7)
            .learn(AbilityId::HEX, 4),
    ])
    .build();
    let nw0 = s.player(axe).current_net_worth().unwrap();
    s.hero(axe).drop_item("item_cheese", arena_east(40));
    s.wait_for_loot(axe, "item_cheese", 1.s());
    assert!(s.player(axe).current_net_worth().unwrap() <= nw0 - 500);

    s.hero(lion)
        .cast_on(AbilityId::HEX, axe)
        .until_effect(axe, EffectId::LION_VOODOO);
    let br_slot = s.view(axe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(axe)
        .try_order(Order::Put {
            slot: br_slot,
            target: dotaoss_proto::PutTarget::Pos(arena_east(-40)),
        })
        .allow_rejected();
    s.advance(200.ms());
    assert!(s.view(axe).has_item(ItemId::IRON_BRANCH));
}

/// A hero whose hull reaches into the home shop's volume, its centre outside, is in the shop: the
/// server lets it at its stash, its sales and its split recipes, as the client says it will.
#[test]
fn hero_touching_the_home_shop_with_its_hull_reaches_its_stash_as_the_client_says() {
    let (mut s, [hero, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SVEN).at(ARENA_WEST).gold(20_000),
            Seat::dire(HeroId::PUDGE),
        ])
        .build();
    s.start_game();
    let edge = Vec2::from_ints(3264, 2750);
    let stash = ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot");
    let take = Order::Swap {
        from: stash,
        to: ItemSlot::of::<3>(),
    };
    // How far past the volume's edge the centre stands, and whether the hull still reaches in.
    for (past, touches) in [(-15, true), (15, true), (60, false)] {
        s.hero(hero).at(ARENA_WEST).buy("item_gloves");
        assert_eq!(s.player(hero).stash_item_ids().len(), 1);
        s.hero(hero).at(offset(edge, past, 0));
        let body = s.view(hero);
        assert_eq!(body.pos, offset(edge, past, 0), "open ground");
        assert_eq!(Fixed::from_int(past) <= body.bound, touches);
        assert_eq!(
            DOTA_HOME_SHOPS.iter().any(|zone| zone.contains(body.pos)),
            past < 0
        );
        let view = s.view_of(hero);
        let told = purchase_context(
            view.as_view(),
            view.seat_player(hero).expect("own seat").as_view(),
            s.session(hero).statics(),
        )
        .hero
        .expect("a living carrier")
        .shops
        .base;
        assert_eq!(told, touches, "client at {past}");
        let (verdict, outcome) = s.hero(hero).try_order_with_parity(take);
        assert_eq!(verdict.is_legal(), touches, "client verdict at {past}");
        assert_eq!(outcome.is_accepted(), touches, "server at {past}");
        if touches {
            assert!(s.player(hero).stash_item_ids().is_empty());
            s.hero(hero).sell("item_gloves");
        }
    }
}
