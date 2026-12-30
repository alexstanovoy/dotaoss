//! Roshan loot drops, Aegis/Cheese/Banner/Refresher Shard lifecycle, and physical inventory guards.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::{DOTA_ID, item_by_key, map_of, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, HeroId, ItemId, ItemSlot, Order, RulePreset, Team, UnitKind,
    Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer,
};

use dotaoss_scenarios::helpers::{kill_roshan, respawn_roshan};

fn roshan_pit_day() -> Vec2 {
    map_of(DOTA_ID).lairs[0].day
}

fn roshan_loot_match<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, handles) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats(seats)
        .build();
    s.start_game();
    for h in handles {
        s.hero(h).stop();
    }
    (s, handles)
}

fn roshan_match(rad_hero: HeroId, dire_hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    roshan_loot_match([
        Seat::rad(rad_hero).at(roshan_pit_day() + Vec2::from_ints(80, 0)),
        Seat::dire(dire_hero).at(ARENA_WEST),
    ])
}

fn loot_items_full(s: &TestServer) -> Vec<ItemId> {
    let mut items: Vec<ItemId> = s.full_view().loot.iter().map(|l| l.item).collect();
    items.sort_by_key(|id| id.0);
    items
}

fn kill_roshan_nth(s: &mut TestServer, killer: SeatHandle, falls: u32) {
    for _ in 1..falls {
        kill_roshan(s, killer);
        respawn_roshan(s);
    }
    kill_roshan(s, killer);
}

fn pickup_loot(s: &mut TestServer, seat: SeatHandle, item: ItemId) {
    let loot_id = s.loot_id(seat, item).expect("loot visible to picker");
    s.hero(seat)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot_id),
        })
        .expect_accepted();
    s.wait_until(3.s(), &format!("hero picks up {item:?}"), |s| {
        s.view(seat).has_item(item)
    });
}

fn savory_cap(s: &TestServer, seat: SeatHandle) -> u32 {
    let effect = s
        .view(seat)
        .effect(EffectId::ROYALE_WITH_CHEESE_SHIELD)
        .expect("Savory Shield effect");
    assert_eq!(effect.stacks, None);
    s.view(seat)
        .barrier_remaining(EffectId::ROYALE_WITH_CHEESE_SHIELD)
}

fn damage_savory_shield() -> (TestServer, SeatHandle, u32) {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_royale_with_cheese"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).item("item_dagon"),
    ])
    .build();
    s.hero(axe)
        .use_item("item_royale_with_cheese")
        .until_effect(axe, EffectId::ROYALE_WITH_CHEESE_SHIELD);
    assert_eq!(savory_cap(&s, axe), 500);
    let hp = s.view(axe).hp;
    s.hero(sven).use_item_on("item_dagon", axe);
    s.wait_until(1.s(), "barrier absorbed Dagon", |srv| {
        savory_cap(srv, axe) < 500
    });
    assert_eq!(s.view(axe).hp, hp);
    let c = savory_cap(&s, axe);
    (s, axe, c)
}

#[test]
fn roshans_first_death_leaves_an_aegis_on_the_ground() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = kill_roshan(&mut s, rad);
    let aegis_pos = s
        .view_of(rad)
        .loot
        .iter()
        .find(|l| l.item == ItemId::AEGIS)
        .expect("Aegis")
        .pos;
    assert!(aegis_pos.within(pit, rules::units(200)));
    assert_eq!(loot_items_full(&s), vec![ItemId::AEGIS]);
}

#[test]
fn roshan_drops_match_kill_count_at_both_times_of_day_without_a_blessing() {
    let blessing = item_by_key("item_ultimate_scepter_2").expect("blessing");
    for start_night in [false, true] {
        let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        if start_night {
            s.time_of_day(true);
            s.advance(100.ms());
        }

        // Fall 1: Aegis only.
        kill_roshan(&mut s, rad);
        assert_eq!(loot_items_full(&s), vec![ItemId::AEGIS]);
        pickup_loot(&mut s, rad, ItemId::AEGIS);
        respawn_roshan(&mut s);

        // Fall 2: Aegis + Roshan's Banner (level 1).
        kill_roshan(&mut s, rad);
        let mut expected2 = vec![ItemId::AEGIS, ItemId::ROSHANS_BANNER];
        expected2.sort_by_key(|id| id.0);
        assert_eq!(loot_items_full(&s), expected2);
        assert_eq!(
            s.full_view()
                .loot
                .iter()
                .find(|l| l.item == ItemId::ROSHANS_BANNER)
                .unwrap()
                .level,
            1
        );
        pickup_loot(&mut s, rad, ItemId::ROSHANS_BANNER);
        respawn_roshan(&mut s);

        // Fall 3: Aegis + Roshan's Banner (level 2) + Cheese + Refresher Shard (no Blessing).
        kill_roshan(&mut s, rad);
        let mut expected3 = vec![
            ItemId::AEGIS,
            ItemId::ROSHANS_BANNER,
            ItemId::CHEESE,
            ItemId::REFRESHER_SHARD,
        ];
        expected3.sort_by_key(|id| id.0);
        assert_eq!(loot_items_full(&s), expected3);
        assert_eq!(
            s.full_view()
                .loot
                .iter()
                .find(|l| l.item == ItemId::ROSHANS_BANNER)
                .unwrap()
                .level,
            2
        );
        assert!(!s.full_view().loot.iter().any(|l| l.item == blessing));
    }
}

#[test]
fn aegis_reincarnates_at_the_death_position_without_rewards_death_counts_or_cooldown_reset() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);

    s.hero(rad)
        .at(ARENA_WEST)
        .learn(AbilityId::RAZE_NEAR, 1)
        .stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(2.s());
    assert!(s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR) > Duration::ZERO);

    let (dire_g0, dire_xp0, death_pos) =
        (s.player(dire).gold(), s.player(dire).xp(), s.view(rad).pos);
    s.hero(rad).set_pools(5, 10);
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(4.s(), "Aegis reincarnation begins", |s| {
        s.player(rad).is_reincarnating()
    });
    s.hero(dire).stop();

    assert!(s.player(dire).gold() - dire_g0 < 10);
    assert_eq!(
        (s.player(dire).xp() - dire_xp0, s.player(rad).deaths),
        (0, 0)
    );
    s.events_for(rad)
        .since(mark)
        .deaths()
        .of_seat(rad)
        .assert_none();

    s.wait_for_respawn(rad, 7.s());
    assert!(s.view(rad).pos.within(death_pos, rules::units(50)));
    assert!(!s.view(rad).has_item(ItemId::AEGIS));
    assert_eq!(
        (s.view(rad).hp, s.view(rad).mana),
        (s.view(rad).max_hp, s.view(rad).max_mana)
    );
    assert!(s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR) > Duration::ZERO);
}

#[test]
fn aegis_lifetime_begins_on_pickup_and_expiry_restores_the_current_pools() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    s.advance(30.s());
    assert!(s.loot_id(rad, ItemId::AEGIS).is_some());
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    let initial_life = s
        .view(rad)
        .item(ItemId::AEGIS)
        .expires_in
        .expect("Aegis expires_in");
    assert!(initial_life.count() >= 298 * rules::TICKS_PER_SECOND);

    s.hero(rad).at(ARENA_WEST).stop();
    s.advance(295.s());
    assert!(s.view(rad).has_item(ItemId::AEGIS));
    s.hero(rad).set_pools(20, 20);
    let (hp0, mana0) = (s.view(rad).hp, s.view(rad).mana);

    s.advance(6.s());
    assert!(!s.view(rad).has_item(ItemId::AEGIS));
    s.expect_effect(rad, EffectId::AEGIS_REGENERATION);
    s.advance(5.5.s());
    assert!(s.view(rad).hp > hp0 + 300 && s.view(rad).mana > mana0 + 150);
}

#[test]
fn an_aegis_cannot_be_dropped_sold_or_put_in_a_backpack() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);

    s.hero(rad).at(Vec2::from_ints(2112, 3128)).stop();
    let pos = s.view(rad).pos;
    let slot = s.view(rad).slot_of(ItemId::AEGIS).unwrap();
    s.hero(rad)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Pos(pos + Vec2::from_ints(50, 0)),
        })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Sell { slot })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_any_rejected();
    assert!(s.view(rad).has_item(ItemId::AEGIS));
}

#[test]
fn an_attack_can_deny_a_ground_aegis_without_a_creep_bounty_or_last_hit() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    let aegis_id = s.loot_id(rad, ItemId::AEGIS).unwrap();
    let gold0 = s.player(rad).gold();
    let cs = |s: &TestServer| {
        s.player(rad)
            .creep_score()
            .map_or((0, 0), |c| (c.last_hits, c.denies))
    };
    let cs0 = cs(&s);
    s.hero(rad)
        .try_order(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(aegis_id),
        })
        .expect_accepted();
    s.wait_until(4.s(), "ground Aegis denied", |s| {
        s.loot_id(rad, ItemId::AEGIS).is_none()
    });
    assert!(!s.view(rad).has_item(ItemId::AEGIS));
    assert_eq!(cs(&s), cs0);
    assert!(s.player(rad).gold() - gold0 < 10);
}

#[test]
fn a_refresher_shard_resets_abilities_but_preserves_item_cooldowns_and_spends_mana() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan_nth(&mut s, rad, 3);
    pickup_loot(&mut s, rad, ItemId::REFRESHER_SHARD);

    s.hero(rad)
        .at(ARENA_WEST)
        .level(6)
        .learn(AbilityId::RAZE_NEAR, 1)
        .item(ItemId::BLINK_DAGGER)
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(2.s());
    s.hero(rad)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast_within(2.s());
    assert!(s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR) > Duration::ZERO);
    assert!(s.view(rad).item_cooldown(ItemId::BLINK_DAGGER) > Duration::ZERO);

    let mana0 = s.view(rad).mana;
    s.hero(rad)
        .use_item(ItemId::REFRESHER_SHARD)
        .until_cast_within(2.s());
    assert!(!s.view(rad).has_item(ItemId::REFRESHER_SHARD));
    assert_eq!(
        s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR),
        Duration::ZERO
    );
    assert!(s.view(rad).item_cooldown(ItemId::BLINK_DAGGER) > Duration::ZERO);
    assert!(s.view(rad).mana < mana0 - 150, "spends 200 mana");
}

#[test]
fn roshan_reclaims_a_late_picked_aegis_and_an_unclaimed_ground_aegis() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    s.set_game_time(420);
    s.advance(100.ms());
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    s.hero(rad).at(ARENA_WEST).set_pools(40, 40).stop();
    respawn_roshan(&mut s);
    assert!(!s.view(rad).has_item(ItemId::AEGIS));
    s.expect_effect(rad, EffectId::AEGIS_REGENERATION);

    kill_roshan(&mut s, rad);
    assert!(s.full_view().loot.iter().any(|l| l.item == ItemId::AEGIS));
    respawn_roshan(&mut s);
    assert!(!s.full_view().loot.iter().any(|l| l.item == ItemId::AEGIS));
}

#[test]
fn expiry_recovery_is_broken_by_an_allied_players_damage_but_not_self_damage() {
    let (mut s, [pudge, oracle, _]) = roshan_loot_match([
        Seat::rad(HeroId::PUDGE)
            .at(roshan_pit_day() + Vec2::from_ints(80, 0))
            .level(7)
            .max_abilities(),
        Seat::rad(HeroId::ORACLE).east(200).level(7).max_abilities(),
        Seat::dire(HeroId::SHADOW_FIEND).east(2000),
    ]);
    kill_roshan(&mut s, pudge);
    pickup_loot(&mut s, pudge, ItemId::AEGIS);
    s.hero(pudge).at(ARENA_WEST).set_pools(60, 100).stop();
    respawn_roshan(&mut s);
    s.expect_effect(pudge, EffectId::AEGIS_REGENERATION);

    s.hero(pudge).cast(AbilityId::ROT).until_cast_within(1.s());
    s.advance(500.ms());
    s.expect_effect(pudge, EffectId::AEGIS_REGENERATION);
    s.hero(pudge).cast(AbilityId::ROT).until_cast_within(1.s());

    s.hero(oracle)
        .cast_on(AbilityId::PURIFYING_FLAMES, pudge)
        .until_cast_within(2.s());
    s.advance(200.ms());
    s.expect_no_effect(pudge, EffectId::AEGIS_REGENERATION);
}

#[test]
fn swapping_aegis_into_an_in_flight_item_errand_cannot_drop_or_share_it() {
    for hand_over in [false, true] {
        let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        kill_roshan(&mut s, rad);
        pickup_loot(&mut s, rad, ItemId::AEGIS);
        s.hero(rad).at(ARENA_WEST).item(ItemId::BOOTS).stop();
        let aegis_slot = s.view(rad).slot_of(ItemId::AEGIS).unwrap();
        let boots_slot = s.view(rad).slot_of(ItemId::BOOTS).unwrap();

        let target = if hand_over {
            let courier = s.courier(rad).unwrap();
            s.unit(courier)
                .at(ARENA_WEST + Vec2::from_ints(700, 0))
                .stop();
            dotaoss_proto::PutTarget::Unit(s.unit_view(courier).id)
        } else {
            dotaoss_proto::PutTarget::Pos(ARENA_WEST + Vec2::from_ints(700, 0))
        };
        s.hero(rad)
            .try_order(Order::Put {
                slot: boots_slot,
                target,
            })
            .expect_accepted();
        s.advance(100.ms());
        s.hero(rad)
            .try_order(Order::Swap {
                from: aegis_slot,
                to: boots_slot,
            })
            .expect_accepted();
        s.advance(4.s());
        assert!(s.view(rad).has_item(ItemId::AEGIS), "hand_over={hand_over}");
    }
}

#[test]
fn an_illusion_copy_of_aegis_does_not_grant_expiry_recovery() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    s.hero(rad).at(ARENA_WEST).stop();
    let ill = s.spawn_manta_illusions(rad)[0];
    respawn_roshan(&mut s);
    s.expect_effect(rad, EffectId::AEGIS_REGENERATION);
    assert!(!s.unit_view(ill).has_effect(EffectId::AEGIS_REGENERATION));
}

#[test]
fn refresher_copies_share_the_use_cooldown_and_pause_it_in_the_backpack() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan_nth(&mut s, rad, 3);
    pickup_loot(&mut s, rad, ItemId::REFRESHER_SHARD);
    let orb = item_by_key("item_refresher").unwrap();
    s.hero(rad)
        .at(ARENA_WEST)
        .item(orb)
        .item("item_mystic_staff")
        .refresh_hero(true, true)
        .stop();

    s.hero(rad)
        .use_item(ItemId::REFRESHER_SHARD)
        .until_cast_within(2.s());
    assert!(s.view(rad).item_cooldown(orb) >= 170.s());

    let orb_slot = s.view(rad).slot_of(orb).unwrap();
    s.hero(rad)
        .try_order(Order::Swap {
            from: orb_slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_accepted();
    let cd0 = s.view(rad).item_cooldown(orb);
    s.advance(3.s());
    assert_eq!(
        s.view(rad).item_cooldown(orb),
        cd0,
        "Refresher cooldown pauses in backpack"
    );
}

#[test]
fn a_banner_preserves_its_level_when_picked_up_dropped_and_taken_again() {
    let (mut s, [rad1, rad2, _]) = roshan_loot_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(roshan_pit_day() + Vec2::from_ints(80, 0)),
        Seat::rad(HeroId::SHADOW_FIEND).east(120),
        Seat::dire(HeroId::SHADOW_FIEND).east(2000),
    ]);
    kill_roshan_nth(&mut s, rad1, 3);
    let ground_l2 = s
        .view_of(rad1)
        .loot
        .iter()
        .filter(|l| l.item == ItemId::ROSHANS_BANNER)
        .max_by_key(|l| l.level)
        .copied()
        .expect("L2 Banner on ground");
    assert_eq!(ground_l2.level, 2);

    s.hero(rad1)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(ground_l2.id),
        })
        .expect_accepted();
    s.wait_until(3.s(), "rad1 picks up L2 Banner", |s| {
        s.view(rad1).has_item(ItemId::ROSHANS_BANNER)
    });
    assert_eq!(s.view(rad1).item(ItemId::ROSHANS_BANNER).level, 2);

    s.hero(rad1).at(ARENA_WEST).stop();
    let slot = s.view(rad1).slot_of(ItemId::ROSHANS_BANNER).unwrap();
    s.hero(rad1)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Pos(ARENA_WEST + Vec2::from_ints(60, 0)),
        })
        .expect_accepted();
    s.wait_until(2.s(), "Banner dropped on ground", |s| {
        !s.view(rad1).has_item(ItemId::ROSHANS_BANNER)
            && s.loot_id(rad2, ItemId::ROSHANS_BANNER).is_some()
    });
    let redropped = s
        .view_of(rad2)
        .loot
        .iter()
        .find(|l| l.item == ItemId::ROSHANS_BANNER)
        .unwrap()
        .level;
    assert_eq!(redropped, 2);

    pickup_loot(&mut s, rad2, ItemId::ROSHANS_BANNER);
    assert_eq!(s.view(rad2).item(ItemId::ROSHANS_BANNER).level, 2);
}

#[test]
fn shopping_during_aegis_reincarnation_keeps_the_purchase_in_stash_after_return() {
    let (mut s, [rad, dire]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan(&mut s, rad);
    pickup_loot(&mut s, rad, ItemId::AEGIS);
    s.hero(rad)
        .at(ARENA_WEST)
        .add_gold(1000)
        .set_pools(5, 100)
        .stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(180, 0))
        .stop()
        .attack(rad);
    s.wait_until(4.s(), "Aegis reincarnation begins", |s| {
        s.player(rad).is_reincarnating()
    });
    s.hero(dire).stop();

    s.hero(rad)
        .try_order(Order::Buy {
            item: ItemId::BOOTS,
        })
        .expect_accepted();
    assert!(s.player(rad).stash_item_ids().contains(&ItemId::BOOTS));
    s.wait_for_respawn(rad, 7.s());
    assert!(s.player(rad).stash_item_ids().contains(&ItemId::BOOTS));
}

#[test]
fn cheese_from_two_separate_ground_pickups_combines_into_one_charged_stack() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    kill_roshan_nth(&mut s, rad, 3);
    pickup_loot(&mut s, rad, ItemId::CHEESE);
    assert_eq!(s.view(rad).item(ItemId::CHEESE).charges, Some(1));

    respawn_roshan(&mut s);
    kill_roshan(&mut s, rad);
    let cheese2 = s
        .loot_id(rad, ItemId::CHEESE)
        .expect("second ground Cheese");
    s.hero(rad)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(cheese2),
        })
        .expect_accepted();
    s.wait_until(3.s(), "second Cheese combines into 2 charges", |s| {
        s.view(rad).item(ItemId::CHEESE).charges == Some(2)
    });
    assert_eq!(
        s.view(rad)
            .items
            .iter()
            .flatten()
            .filter(|i| i.id == ItemId::CHEESE)
            .count(),
        1
    );
}

#[test]
fn killing_roshan_does_not_capture_any_watchers_after_734_removed_that_reward() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let all_neutral = |s: &TestServer| {
        let mut count = 0;
        let ok = s
            .full_view()
            .units()
            .filter(|u| u.kind == UnitKind::Watcher)
            .all(|w| {
                count += 1;
                w.team == Team::Neutral
            });
        count > 0 && ok
    };
    assert!(all_neutral(&s));
    kill_roshan(&mut s, rad);
    s.advance(200.ms());
    assert!(all_neutral(&s));
}

#[test]
fn physical_inventory_aegis_recipient_eligibility_is_enforced_by_direct_pickup_and_by_receipt() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let pit = kill_roshan(&mut s, rad);
    let aegis_id = s.loot_id(rad, ItemId::AEGIS).unwrap();

    let courier = s.courier(rad).unwrap();
    s.unit(courier).at(pit + Vec2::from_ints(-60, 0)).stop();
    s.unit(courier)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(aegis_id),
        })
        .expect_any_rejected();
    assert!(s.loot_id(rad, ItemId::AEGIS).is_some());

    let ill = s.spawn_manta_illusions(rad)[0];
    s.unit(ill)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(aegis_id),
        })
        .expect_any_rejected();

    pickup_loot(&mut s, rad, ItemId::AEGIS);
    let slot = s.view(rad).slot_of(ItemId::AEGIS).unwrap();
    let courier_id = s.unit_view(courier).id;
    s.hero(rad)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Unit(courier_id),
        })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Unit(ill.id()),
        })
        .expect_any_rejected();
    assert!(s.view(rad).has_item(ItemId::AEGIS));
}

#[test]
fn physical_inventory_an_illusion_cannot_turn_copied_inventory_into_ground_items_stash_items_or_sale_proceeds()
 {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .at(Vec2::from_ints(2112, 3128))
        .item(ItemId::BOOTS)
        .stop();
    let boots_slot = s.view(rad).slot_of(ItemId::BOOTS).unwrap();
    let ill = s.spawn_manta_illusions(rad)[0];
    let (gold0, ill_pos) = (s.player(rad).gold(), s.unit_view(ill).pos);

    s.unit(ill)
        .try_order(Order::Put {
            slot: boots_slot,
            target: dotaoss_proto::PutTarget::Pos(ill_pos + Vec2::from_ints(40, 0)),
        })
        .expect_any_rejected();
    s.unit(ill)
        .try_order(Order::Swap {
            from: boots_slot,
            to: ItemSlot::of::<9>(),
        })
        .expect_any_rejected();
    s.unit(ill)
        .try_order(Order::Sell { slot: boots_slot })
        .expect_any_rejected();
    s.advance(200.ms());
    assert!(s.full_view().loot.is_empty());
    assert!(!s.player(rad).stash_item_ids().contains(&ItemId::BOOTS));
    assert!(s.player(rad).gold() - gold0 < 5);
}

#[test]
fn physical_inventory_an_illusion_cannot_receive_a_real_item_or_charge() {
    let (mut s, [rad, _]) = roshan_match(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).at(ARENA_WEST).item(ItemId::BOOTS).stop();
    let boots_slot = s.view(rad).slot_of(ItemId::BOOTS).unwrap();
    let ill = s.spawn_manta_illusions(rad)[0];

    s.hero(rad)
        .try_order(Order::Put {
            slot: boots_slot,
            target: dotaoss_proto::PutTarget::Unit(ill.id()),
        })
        .expect_any_rejected();
    assert!(s.view(rad).has_item(ItemId::BOOTS));

    s.hero(rad)
        .try_order(Order::Put {
            slot: boots_slot,
            target: dotaoss_proto::PutTarget::Pos(ARENA_WEST + Vec2::from_ints(50, 0)),
        })
        .expect_accepted();
    s.wait_until(2.s(), "Boots on ground", |s| {
        s.loot_id(rad, ItemId::BOOTS).is_some()
    });
    let ground_boots = s.loot_id(rad, ItemId::BOOTS).unwrap();
    s.unit(ill)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(ground_boots),
        })
        .expect_any_rejected();
    assert!(s.loot_id(rad, ItemId::BOOTS).is_some());
}

#[test]
fn block_of_cheese_regenerates_one_hundred_barrier_per_second() {
    let (mut s, axe, mut before) = damage_savory_shield();
    s.wait_until(6.2.s(), "Savory Shield starts recharging", |srv| {
        savory_cap(srv, axe) > before
    });
    before = savory_cap(&s, axe);
    assert!(before < 400);
    s.advance(1.s());
    assert_eq!(savory_cap(&s, axe) - before, 100);
}

#[test]
fn block_of_cheese_waits_to_recharge_after_an_absorbed_enemy_hit() {
    let (mut s, axe, before) = damage_savory_shield();
    s.advance(1.s());
    assert_eq!(savory_cap(&s, axe), before);
}

#[test]
fn royale_with_cheese_grants_500_damage_barrier() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item(ItemId::ROYALE_WITH_CHEESE),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(37)
    .build();
    s.hero(sven)
        .use_item(ItemId::ROYALE_WITH_CHEESE)
        .until_cast();
    let hp0 = s.view(sven).hp;
    s.deal_damage(sven, sven, 300, DamageKind::Pure);
    assert_eq!(
        s.view(sven).hp,
        hp0,
        "500 Savory Shield absorbs 300 Pure damage completely"
    );
}

#[test]
fn roshan_scepter_waits_for_a_free_slot_and_is_never_consumed_on_pickup() {
    use dotaoss_core::item_by_key;
    use dotaoss_proto::EntityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::Order;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let rs = item_by_key("item_ultimate_scepter_roshan").unwrap();
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(80),
    ])
    .build();
    for _ in 0..9 {
        s.hero(r).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(r).items.iter().flatten().count(), 9);

    let drop_pos = offset(ARENA_WEST, 50, 0);
    let drop_and_find = |s: &mut TestServer| -> EntityId {
        s.hero(d).item(rs).drop_item(rs, drop_pos);
        s.wait_for_loot(r, rs, 1.s())
    };
    // Dota 7.42a (build 7029) consumes none on pickup: with nine items held it stays on the ground.
    let loot1 = drop_and_find(&mut s);
    s.hero(r)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot1),
        })
        .allow_rejected();
    s.advance(500.ms());
    assert!(s.view_of(r).loot.iter().any(|l| l.id == loot1));
    assert!(!s.player(r).has_scepter_blessing());

    // One slot free, it takes that slot and waits there to be used.
    s.hero(r)
        .drop_item(ItemId::IRON_BRANCH, offset(ARENA_WEST, 0, 60));
    s.hero(r).take(loot1);
    s.wait_for_item(r, rs, 2.s());
    s.advance(500.ms());
    assert!(s.view(r).has_item(rs));
    assert!(!s.player(r).has_scepter_blessing());
    s.hero(r).use_item(rs).until_cast();
    assert!(s.player(r).has_scepter_blessing());

    // A blessed hero picks up another all the same.
    let loot2 = drop_and_find(&mut s);
    s.hero(r).take(loot2);
    s.wait_for_item(r, rs, 2.s());
    assert!(s.view_of(r).loot.iter().all(|l| l.id != loot2));
}
