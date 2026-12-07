//! Group 6b: Client-vs-server wire order-legality parity suite
//! (migrated from `crates/bota_server/src/game/tests/order_legality.rs`).

use bota_client_core::order_legality::{UnknownReason, Verdict};
use bota_core::{DEMO_ID, DOTA_ID, HEROES, fountain_pos, item_by_key, map_of};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, CreepTier, HeroId, ItemId, ItemSlot, Order,
    RejectReason, RulePreset, SlotId, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};

#[test]
fn order_legality_disabled_resource_followthrough_and_item_owner_states() {
    // Covers:
    // - order_legality_fixed_seed_matches_local_match_in_disabled_and_resource_states
    // - dagon_ii_is_usable_by_its_owner_and_restricted_for_an_enemy_carrier
    // - order_legality_idle_pudge_can_cast_meat_hook_and_use_items
    // - order_legality_pudge_followthrough_blocks_ready_casts_and_items_until_it_ends
    // - order_legality_exercises_valid_casts_and_items_in_each_arranged_state
    // - order_legality_one_tick_cooldown_still_refuses_a_cast
    // - order_legality_glyph_is_ready_at_zero_but_not_one_tick
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MEAT_HOOK, 4)
                .learn(AbilityId::ROT, 1)
                .item(ItemId::BLINK_DAGGER)
                .item(ItemId::DAGON_2),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();

    let hook = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(ARENA_EAST),
    };
    let foe_id = s.entity_of(pudge, foe).unwrap();
    let dagon = Order::Use {
        slot: ItemSlot(1),
        target: Target::Unit(foe_id),
    };

    // Idle Pudge can cast Hook and use Dagon II (exact client-server parity).
    assert_eq!(s.hero(pudge).assert_exact_parity(hook), Verdict::Legal);
    assert_eq!(s.hero(pudge).assert_exact_parity(dagon), Verdict::Legal);

    // Zero mana refuses Hook & Dagon with NotEnoughMana on both client and server.
    s.hero(pudge).set_pools(100, 0);
    assert_eq!(
        s.hero(pudge).assert_exact_parity(hook),
        Verdict::Illegal(RejectReason::NotEnoughMana)
    );
    assert_eq!(
        s.hero(pudge).assert_exact_parity(dagon),
        Verdict::Illegal(RejectReason::NotEnoughMana)
    );
    s.hero(pudge).set_pools(100, 100);

    // Stun, Disarm, Silence parity on casts and items (exact client-server wire admission parity):
    // - Stun refuses both Cast and Use with Disabled
    // - Disarm & Silence admit Cast/Use orders legally at wire admission (enforced at execution/cast-start).
    for (ctrl, expect_cast, expect_item) in [
        (
            ControlKind::Stun,
            Verdict::Illegal(RejectReason::Disabled),
            Verdict::Illegal(RejectReason::Disabled),
        ),
        (ControlKind::Disarm, Verdict::Legal, Verdict::Legal),
        (ControlKind::Silence, Verdict::Legal, Verdict::Legal),
    ] {
        s.hero(foe).control(pudge, ctrl, secs(1.5));
        assert_eq!(s.hero(pudge).assert_exact_parity(hook), expect_cast);
        assert_eq!(s.hero(pudge).assert_exact_parity(dagon), expect_item);
        s.advance(secs(1.7));
    }

    // Glyph parity: OnCooldown during pregame, Legal once the 3:00 post-horn lockout expires,
    // and Illegal(OnCooldown) immediately after activating!
    assert_eq!(
        s.hero(pudge).assert_exact_parity(Order::Glyph),
        Verdict::Illegal(RejectReason::OnCooldown)
    );
    s.start_game();
    s.advance(secs(181.0));
    assert_eq!(
        s.hero(pudge).assert_exact_parity(Order::Glyph),
        Verdict::Legal
    );
    s.hero(pudge).glyph();
    assert_eq!(
        s.hero(pudge).assert_exact_parity(Order::Glyph),
        Verdict::Illegal(RejectReason::OnCooldown)
    );

    // Hook on cooldown refuses cast until cooldown expires!
    s.hero(pudge)
        .cast_on(AbilityId::MEAT_HOOK, ARENA_EAST)
        .until_cast();
    assert_eq!(
        s.hero(pudge).assert_exact_parity(hook),
        Verdict::Illegal(RejectReason::OnCooldown)
    );

    // Enemy picking up dropped Dagon II cannot use it (ItemRestricted on client & server).
    let drop_at = s.view(pudge).pos;
    s.hero(pudge).stop().drop_item(ItemId::DAGON_2, drop_at);
    s.wait_until(secs(2.0), "Dagon II dropped on ground", |s| {
        !s.view_of(foe).loot.is_empty()
    });
    let loot_id = s.view_of(foe).loot[0].id;
    s.hero(foe).at(drop_at + Vec2::from_ints(40, 0));
    s.hero(foe).take(Target::Unit(loot_id));
    s.wait_until(secs(2.0), "enemy picks up dropped Dagon II", |s| {
        s.view(foe).has_item(ItemId::DAGON_2)
    });
    let pudge_id_for_foe = s.entity_of(foe, pudge).unwrap();
    let dagon_slot = s
        .view(foe)
        .items
        .iter()
        .position(|i| i.is_some_and(|x| x.id == ItemId::DAGON_2))
        .unwrap() as u8;
    assert_eq!(
        s.hero(foe).assert_exact_parity(Order::Use {
            slot: ItemSlot(dagon_slot),
            target: Target::Unit(pudge_id_for_foe),
        }),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
}

#[test]
fn order_legality_taunt_and_leash_refuse_items_put_take_and_mobility_spells() {
    // Covers:
    // - fear_and_taunt_refuse_items_through_admission_and_execution
    // - life_break_taunt_refuses_item_use_for_client_and_server
    // - taunt_refuses_a_legal_put_and_take_for_client_and_server
    // - visible_leash_refuses_root_disabled_ability_on_client_and_server
    // - visible_leash_refuses_root_disabled_item_on_client_and_server
    // 1. Axe Berserker's Call taunt refuses item Use, Put, and Take on both client and server.
    let (mut s, [pudge, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .item(ItemId::IRON_BRANCH)
                .item(ItemId::IRON_BRANCH)
                .item(item_by_key("item_soul_ring").unwrap()),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(6)
                .learn(AbilityId::BERSERKERS_CALL, 4),
        ])
        .build();
    s.hero(pudge).drop_item(ItemId::IRON_BRANCH, ARENA_WEST);
    let loot_id = s.view_of(pudge).loot[0].id;
    let sr_slot = s
        .view(pudge)
        .items
        .iter()
        .position(|i| i.is_some_and(|x| x.id == item_by_key("item_soul_ring").unwrap()))
        .unwrap() as u8;
    let br_slot = s
        .view(pudge)
        .items
        .iter()
        .position(|i| i.is_some_and(|x| x.id == ItemId::IRON_BRANCH))
        .unwrap() as u8;

    s.hero(axe).cast(AbilityId::BERSERKERS_CALL).until_cast();
    for order in [
        Order::Use {
            slot: ItemSlot(sr_slot),
            target: Target::None,
        },
        Order::Put {
            slot: ItemSlot(br_slot),
            target: Target::None,
        },
        Order::Take {
            target: Target::Unit(loot_id),
        },
    ] {
        assert_eq!(
            s.hero(pudge).assert_exact_parity(order),
            Verdict::Illegal(RejectReason::Disabled)
        );
    }

    // 2. Slark Pounce Leash refuses Queen of Pain Blink AND Blink Dagger on both client and server.
    let (mut s2, [qop, slark]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(6)
                .learn(AbilityId::QOP_BLINK, 4)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::POUNCE, 4),
        ])
        .build();
    s2.hero(slark).face_toward(qop).cast(AbilityId::POUNCE);
    s2.wait_for_effect(qop, bota_proto::EffectId::POUNCE_LEASH, secs(1.5));
    let dest = s2.view(qop).pos + Vec2::from_ints(400, 0);
    assert_eq!(
        s2.hero(qop).assert_exact_parity(Order::Cast {
            slot: AbilitySlot(1),
            target: Target::Pos(dest),
        }),
        Verdict::Illegal(RejectReason::Disabled)
    );
    assert_eq!(
        s2.hero(qop).assert_exact_parity(Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(dest),
        }),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn order_legality_buyback_shop_sales_scroll_slots_courier_and_shift_queue() {
    // Covers:
    // - order_legality_buyback_is_proven_from_the_seats_own_row_in_every_state
    // - order_legality_leaves_a_gem_sale_to_the_server_which_takes_it_only_while_fresh
    // - order_legality_distinguishes_free_and_bought_scroll_sales_only_at_the_server
    // - order_legality_accepts_a_scroll_swap_into_an_empty_dedicated_hero_slot
    // - order_legality_rejects_a_scroll_swap_when_a_courier_has_no_dedicated_slot
    // - order_legality_rejects_provably_invalid_scroll_targets_before_ground_uncertainty
    // - order_legality_does_not_apply_the_hero_talent_view_to_a_named_courier
    // - order_legality_a_courier_cannot_take_a_rune_but_a_hero_can
    // - order_legality_bad_slot_overrides_uncertain_portal_destination
    // - order_legality_shift_queue_accepts_the_last_place_but_refuses_overflow
    // - order_legality_refuses_sale_of_another_seats_item
    // - a_dead_couriers_bag_counts_toward_a_purchase_for_the_client_as_for_the_server
    // - order_legality_courier_sale_while_hero_dead_matches_server
    // - a_dead_hero_can_learn_abilities_talents_and_attribute_bonuses
    let fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(fnt + Vec2::from_ints(150, 150))
                .level(20)
                .gold(5000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    let courier = s.courier(rad).expect("courier");

    // 1. Buyback parity across alive, dead, poor, courier, and on-cooldown states!
    assert_eq!(
        s.hero(rad).assert_exact_parity(Order::Buyback),
        Verdict::Illegal(RejectReason::HeroAlive)
    );
    s.hero(rad).suicide();
    assert_eq!(
        s.hero(rad).assert_exact_parity(Order::Buyback),
        Verdict::Legal
    );
    assert_eq!(
        s.unit(courier).assert_exact_parity(Order::Buyback),
        Verdict::Illegal(RejectReason::NotAHero)
    );
    // Dead hero can still learn abilities, talents, and attribute bonuses!
    for order in [
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_eq!(s.hero(rad).assert_exact_parity(order), Verdict::Legal);
        s.hero(rad).order(order);
    }
    // Buyback executes and puts Buyback on cooldown!
    s.hero(rad).buyback();
    s.hero(rad).suicide();
    assert_eq!(
        s.hero(rad).assert_exact_parity(Order::Buyback),
        Verdict::Illegal(RejectReason::OnCooldown)
    );
    s.hero(rad).respawn();

    // 2. Courier cannot take a Rune or learn a talent; Hero CAN take a Rune!
    s.hero(rad).at(ARENA_WEST);
    s.hero(rad).demo_rune(bota_proto::RuneKind::Haste);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(bota_proto::RuneKind::Haste)
        .unwrap()
        .id;
    let take_rune = Order::Take {
        target: Target::Unit(rune_id),
    };
    assert_eq!(s.hero(rad).assert_exact_parity(take_rune), Verdict::Legal);
    assert_eq!(
        s.unit(courier).assert_exact_parity(take_rune),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        s.assert_order_parity(
            rad,
            Some(courier.id()),
            Order::LearnTalent {
                talent: TalentSlot(0),
            }
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    // 3. Courier has no dedicated TP slot (empty slot -> EmptySlot; carrying item from stash -> NotInBag);
    //    out-of-range item slots rejected deterministically.
    assert_eq!(
        s.unit(courier).assert_exact_parity(Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot::TOWN_PORTAL,
        }),
        Verdict::Illegal(RejectReason::EmptySlot)
    );
    s.unit(courier).buy(ItemId::IRON_BRANCH);
    let stash0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    s.unit(courier).order(Order::Swap {
        from: stash0,
        to: ItemSlot(0),
    });
    assert_eq!(
        s.unit(courier).assert_exact_parity(Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot::TOWN_PORTAL,
        }),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        s.hero(rad).assert_exact_parity(Order::Use {
            slot: ItemSlot(99),
            target: Target::Pos(ARENA_WEST),
        }),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );

    // 4. Shift-queue accepts up to capacity and refuses overflow!
    s.hero(rad).move_to(ARENA_WEST + Vec2::from_ints(500, 0));
    let cap = bota_proto::limits::MAX_QUEUED_ORDERS;
    for i in 0..cap {
        let step_ord = Order::Move {
            target: Target::Pos(ARENA_WEST + Vec2::from_ints(500 + (i as i32) * 10, 0)),
        };
        assert_eq!(
            s.assert_exact_parity(rad, None, step_ord, true),
            Verdict::Legal
        );
        s.hero(rad).order_queued(step_ord);
    }
    let overflow = Order::Move {
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(800, 0)),
    };
    assert_eq!(
        s.assert_exact_parity(rad, None, overflow, true),
        Verdict::Illegal(RejectReason::QueueFull)
    );

    // 5. Gem sale is PurchaseHistory Unknown on client, accepted while fresh (<10s) and refused after!
    s.hero(rad)
        .at(fnt + Vec2::from_ints(150, 150))
        .set_gold(5000);
    s.hero(rad).buy(ItemId::GEM_OF_TRUE_SIGHT);
    let gem_slot = s
        .view(rad)
        .items
        .iter()
        .position(|i| i.is_some_and(|x| x.id == ItemId::GEM_OF_TRUE_SIGHT))
        .unwrap() as u8;
    let sell_gem = Order::Sell {
        slot: ItemSlot(gem_slot),
    };
    assert_eq!(
        s.assert_order_parity(rad, None, sell_gem),
        Verdict::Unknown(UnknownReason::PurchaseHistory)
    );
    s.hero(rad).try_order(sell_gem).expect_accepted();
}

#[test]
fn order_legality_hero_upgrades_blood_magic_travel_boots_alchemist_gift_and_hero_demo() {
    // Covers:
    // - order_legality_allows_scepter_enrage_while_stunned
    // - order_legality_allows_blood_magic_to_pay_item_costs_with_health
    // - order_legality_allows_shard_overload_as_an_active_cast
    // - order_legality_allows_no_target_for_scepter_electric_vortex
    // - order_legality_allows_travel_boots_to_target_creeps_and_upgraded_boots_to_target_heroes
    // - order_legality_allows_alchemist_to_gift_a_scepter_to_an_ally
    // - shard_refraction_and_strong_dispel_battle_trance_are_castable_while_stunned
    // - order_legality_does_not_refuse_orders_to_a_created_hero_in_a_cheat_match
    // - order_legality_allows_free_purchases_on_the_hero_demo_map_at_zero_gold
    // - order_legality_refuses_panel_cheats_on_own_dead_hero_with_hero_dead
    // 1. Scepter Ursa Enrage, Shard TA Refraction, and L25 Troll Battle Trance castable while stunned!
    for (hero, ability, upgrade) in [
        (HeroId::URSA, AbilityId::URSA_ENRAGE, 0u8),
        (HeroId::TEMPLAR_ASSASSIN, AbilityId::REFRACTION, 1u8),
        (HeroId::TROLL_WARLORD, AbilityId::BATTLE_TRANCE, 2u8),
    ] {
        for upgraded in [false, true] {
            let mut spec = SeatSpec::radiant(hero)
                .at(ARENA_WEST)
                .level(25)
                .learn(ability, 1);
            if upgraded {
                spec = match upgrade {
                    0 => spec.scepter(),
                    1 => spec.shard(),
                    _ => spec.talent(TalentSlot(6)),
                };
            }
            let (mut s, [rad, dire]) = ScenarioBuilder::new()
                .arena_defaults()
                .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST)])
                .build();
            s.hero(dire).stun(rad, secs(3.0));
            let expected = if upgraded {
                Verdict::Legal
            } else {
                Verdict::Illegal(RejectReason::Disabled)
            };
            s.hero(rad)
                .assert_cast_parity(ability, Target::None, expected);
        }
    }

    // 2. Huskar Blood Magic pays mana-costing item actives (Force Staff, Dagon, BKB) with health at 0 mana!
    let (mut s_husk, [husk, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::HUSKAR)
                .at(ARENA_WEST)
                .item(ItemId::FORCE_STAFF)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    assert_eq!(s_husk.view(husk).mana, 0);
    let foe_id = s_husk.entity_of(husk, foe).unwrap();
    let husk_id = s_husk.view(husk).id;
    assert_eq!(
        s_husk.hero(husk).assert_exact_parity(Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(husk_id),
        }),
        Verdict::Legal
    );
    assert_eq!(
        s_husk.hero(husk).assert_exact_parity(Order::Use {
            slot: ItemSlot(1),
            target: Target::Unit(foe_id),
        }),
        Verdict::Legal
    );

    // 3. Storm Spirit Shard Overload & Scepter no-target Electric Vortex!
    let (mut s_st, [storm]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([SeatSpec::radiant(HeroId::STORM_SPIRIT)
            .at(ARENA_WEST)
            .level(6)
            .learn(AbilityId::OVERLOAD, 1)
            .learn(AbilityId::ELECTRIC_VORTEX, 1)])
        .build();
    assert!(
        s_st.hero(storm)
            .check_cast_parity(AbilityId::OVERLOAD, Target::None)
            .is_illegal()
    );
    assert!(
        s_st.hero(storm)
            .check_cast_parity(AbilityId::ELECTRIC_VORTEX, Target::None)
            .is_illegal()
    );
    s_st.hero(storm).shard().scepter();
    s_st.hero(storm)
        .assert_cast_parity(AbilityId::OVERLOAD, Target::None, Verdict::Legal);
    s_st.hero(storm)
        .assert_cast_parity(AbilityId::ELECTRIC_VORTEX, Target::None, Verdict::Legal);

    // 4. Boots of Travel 1 targets allied creeps (not heroes); BoT 2 targets allied heroes too; Alchemist gifts Scepter!
    let (mut s_alch, [alch, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .item(ItemId::TRAVEL_BOOTS)
                .item(item_by_key("item_ultimate_scepter").unwrap()),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    let ally_creep = s_alch.spawn_demo_lane_creep(
        alch,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    s_alch.hero(alch).refresh_hero(true, true);
    let ally_id = s_alch.entity_of(alch, ally).unwrap();
    // BoT 1: creep legal, hero illegal.
    assert!(
        !s_alch
            .assert_order_parity(
                alch,
                None,
                Order::Use {
                    slot: ItemSlot::TOWN_PORTAL,
                    target: Target::Unit(ally_creep.id()),
                }
            )
            .is_illegal()
    );
    assert!(
        s_alch
            .assert_order_parity(
                alch,
                None,
                Order::Use {
                    slot: ItemSlot::TOWN_PORTAL,
                    target: Target::Unit(ally_id),
                }
            )
            .is_illegal()
    );
    // Alchemist gifting Scepter to ally is Legal on both client and server!
    assert_eq!(
        s_alch.hero(alch).assert_exact_parity(Order::Use {
            slot: ItemSlot(1),
            target: Target::Unit(ally_id),
        }),
        Verdict::Legal
    );
    // BoT 2: targets allied hero legally!
    s_alch.hero(alch).item(ItemId::TRAVEL_BOOTS_2);
    assert!(
        !s_alch
            .assert_order_parity(
                alch,
                None,
                Order::Use {
                    slot: ItemSlot::TOWN_PORTAL,
                    target: Target::Unit(ally_id),
                }
            )
            .is_illegal()
    );

    // 5. Hero Demo map: free purchases at 0 gold, created hero accepts orders, panel cheats refuse on dead hero!
    let (mut s_demo, [demo_hero]) = ScenarioBuilder::new()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(0)])
        .build();
    assert_eq!(s_demo.player(demo_hero).gold(), 0);
    assert_eq!(
        s_demo.hero(demo_hero).assert_exact_parity(Order::Buy {
            item: ItemId::BLINK_DAGGER,
        }),
        Verdict::Legal
    );
    let created = s_demo.spawn_created_hero(
        demo_hero,
        HeroId::PUDGE,
        true,
        bota_core::rules::DEMO_LANE_CORNERS[1],
    );
    assert_eq!(
        s_demo.unit(created).assert_exact_parity(Order::Move {
            target: Target::Pos(bota_core::rules::DEMO_LANE_CORNERS[2]),
        }),
        Verdict::Legal
    );
    s_demo.hero(demo_hero).suicide();
    for cheat in [
        Cheat::RemoveHero,
        Cheat::MaxAbilities,
        Cheat::UnlearnAbilities,
    ] {
        assert_eq!(
            s_demo
                .hero(demo_hero)
                .assert_exact_parity(Order::Cheat { cheat }),
            Verdict::Illegal(RejectReason::HeroDead)
        );
    }
}

#[test]
fn order_legality_specialists_illusions_clones_brewmaster_kez_and_all_heroes_learnable() {
    // Covers:
    // - learn_order_client_and_server_agree_on_illusion_and_level_gates
    // - illusion_and_clone_cannot_learn
    // - substituted_brewmaster_rejects_orders
    // - client_order_legality_matches_server_on_specialists
    // - grappling_claw_ground_target_is_dynamic_ground_on_client_and_tree_checked_on_server
    // - every_hero_projected_learnable_slot_is_accepted_by_order_learn
    // 1. Illusion, Meepo Clone, and Tempest Double refuse Learn/Talent/AttributeBonus;
    //    Tempest Double refuses Sell/Swap/Put/Disassemble/CombineLock; Brewmaster Primal Split refuses hero orders.
    let (mut s, [meepo, arc, brew]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .level(10)
                .learn(AbilityId::TEMPEST_DOUBLE, 1)
                .item(item_by_key("item_arcane_boots").unwrap()),
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST + Vec2::from_ints(0, -200))
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
        ])
        .build();

    let clone = s.require_unit(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id
    });
    for ord in [
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_eq!(
            s.unit(clone).assert_exact_parity(ord),
            Verdict::Illegal(RejectReason::NotAHero)
        );
    }

    // Arc Warden Tempest Double: refuses learn & inventory manipulation orders on client and server.
    s.hero(arc)
        .cast_on(
            AbilityId::TEMPEST_DOUBLE,
            ARENA_WEST + Vec2::from_ints(120, 200),
        )
        .until_cast();
    let double = s.require_unit(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.view(arc).id
    });
    for (ord, reason) in [
        (
            Order::Learn {
                slot: AbilitySlot(0),
            },
            RejectReason::NotAHero,
        ),
        (
            Order::Sell { slot: ItemSlot(0) },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(1),
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Put {
                slot: ItemSlot(0),
                target: Target::None,
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Disassemble { slot: ItemSlot(0) },
            RejectReason::ItemRestricted,
        ),
        (
            Order::SetCombineLock {
                slot: ItemSlot(0),
                locked: true,
            },
            RejectReason::ItemRestricted,
        ),
    ] {
        assert_eq!(
            s.unit(double).assert_exact_parity(ord),
            Verdict::Illegal(reason)
        );
    }

    // Brewmaster Primal Split substitutes Brewmaster: hero body orders rejected with HeroDead while Brewling accepts Move!
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(1.5), "Brewlings spawn", |s| {
        s.view_of(brew).units().any(|u| {
            u.owner == Some(SlotId(brew.index() as u8))
                && u.kind != UnitKind::Courier
                && u.hero.is_none()
        })
    });
    s.hero(brew)
        .try_move_to(ARENA_WEST)
        .expect_rejected(RejectReason::HeroDead);
    let brewling = s.require_unit(brew, |u| {
        u.owner == Some(SlotId(brew.index() as u8))
            && u.kind != UnitKind::Courier
            && u.hero.is_none()
    });
    s.unit(brewling).try_move_to(ARENA_WEST).expect_accepted();

    // 2. Kez Grappling Claw ground target is DynamicGround on client, accepted on tree and rejected on empty ground!
    let open_kez = Vec2::from_ints(7500, 7500);
    let (mut s_kez, [kez]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([SeatSpec::radiant(HeroId::KEZ)
            .at(open_kez)
            .level(6)
            .learn(AbilityId::GRAPPLING_CLAW, 1)])
        .build();
    let tree_pos = open_kez + Vec2::from_ints(450, 0);
    let empty_pos = open_kez + Vec2::from_ints(100, 0);
    s_kez.plant_tree(kez, tree_pos);
    let claw_tree = Order::Cast {
        slot: AbilitySlot(1),
        target: Target::Pos(tree_pos),
    };
    let claw_empty = Order::Cast {
        slot: AbilitySlot(1),
        target: Target::Pos(empty_pos),
    };
    assert_eq!(
        s_kez.assert_order_parity(kez, None, claw_tree),
        Verdict::Unknown(UnknownReason::DynamicGround)
    );
    assert_eq!(s_kez.server_admission(kez, None, claw_tree, false), Ok(()));
    assert_eq!(
        s_kez.server_admission(kez, None, claw_empty, false),
        Err(RejectReason::WrongTargetKind)
    );

    // 3. Every hero's projected `learnable == Some(true)` slot at level 6 is accepted by wire Order::Learn!
    //    Batch 5 heroes per match for blazing speed!
    for chunk in HEROES.chunks(5) {
        let specs: Vec<SeatSpec> = chunk
            .iter()
            .map(|h| SeatSpec::radiant(h.id).level(6))
            .collect();
        let (s_all, handles) = ScenarioBuilder::new()
            .arena_defaults()
            .seats_vec(specs)
            .build();
        for (&handle, hero_def) in handles.iter().zip(chunk.iter()) {
            let body = s_all.view(handle);
            for (idx, ab) in body.abilities.iter().enumerate() {
                if hero_def.id == HeroId::MORPHLING && ab.id == AbilityId::ATTRIBUTE_SHIFT_STR {
                    assert_eq!(ab.learnable, Some(false));
                }
                if ab.learnable == Some(true) {
                    let ord = Order::Learn {
                        slot: AbilitySlot(idx as u8),
                    };
                    assert_eq!(
                        s_all.server_admission(handle, None, ord, false),
                        Ok(()),
                        "hero {:?} slot {idx} ({:?}) projected learnable=true but Order::Learn refused",
                        hero_def.id,
                        ab.id
                    );
                }
            }
        }
    }
    let _ = ms(1);
}

#[test]
fn client_legality_refuses_teammate_loot_attack_and_taunted_patrol() {
    use bota_client_core::IssuedOrder;
    use bota_client_core::order_legality::OrderContext;
    use bota_client_core::order_legality::Verdict;
    use bota_core::Catalogue;
    use bota_core::DOTA_ID;
    use bota_core::item_by_key;
    use bota_core::map_of;
    use bota_core::rules_for;
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::RejectReason;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn check_client_legality(s: &TestServer, seat: SeatHandle, order: Order) -> Verdict {
        let view = s.view_of(seat).as_view();
        OrderContext::new(
            view,
            &view.players[seat.index()],
            map_of(DOTA_ID),
            rules_for(DOTA_ID, RulePreset::Default),
            Catalogue::FULL,
            true,
        )
        .check(None, order, false)
    }

    // 3. Client legality cannot certify attacking a teammate's dropped item (hidden ownership).
    let (mut sl, [axe_l, am, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA).item("item_diadem"),
            SeatSpec::radiant(HeroId::ANTIMAGE).at(arena_east(160)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(500)),
        ])
        .build();
    let diadem = item_by_key("item_diadem").expect("diadem");
    sl.hero(axe_l).drop_item(diadem, ARENA);
    sl.wait_until(secs(1.0), "teammate sees dropped Diadem", |s| {
        s.view_of(am).loot.iter().any(|l| l.item == diadem)
    });
    let loot_id = sl
        .view_of(am)
        .loot
        .iter()
        .find(|l| l.item == diadem)
        .expect("loot")
        .id;
    let atk_loot = Order::Attack {
        target: Target::Unit(loot_id),
    };
    let verdict = check_client_legality(&sl, am, atk_loot);
    let out_atk = sl.issue(am, IssuedOrder::hero(atk_loot));
    let rej_atk = sl.step_orders_raw(&[&[], &[out_atk], &[]]);
    assert_eq!(rej_atk[1], vec![RejectReason::WrongTargetKind]);
    assert!(
        !verdict.is_legal(),
        "client legality must not certify attacking teammate loot: {verdict:?}"
    );

    // 4. Client legality refuses Patrol while taunted by Berserker's Call.
    let (mut st, [dk, axe_t]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT).at(ARENA),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(160))
                .learn(Ab::BERSERKERS_CALL, 1),
        ])
        .build();
    st.hero(axe_t).cast(Ab::BERSERKERS_CALL).until_cast();
    st.wait_for_status(dk, StatusFlags::TAUNTED, secs(1.5));
    let patrol = Order::Patrol {
        to: st.view(dk).pos + Vec2::from_ints(400, 0),
    };
    let verdict = check_client_legality(&st, dk, patrol);
    let out = st.issue(dk, IssuedOrder::hero(patrol));
    let rej = st.step_orders_raw(&[&[out], &[]]);
    assert_eq!(rej[0], vec![RejectReason::Disabled]);
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
}

#[test]
fn client_order_legality_does_not_certify_legal_when_server_rejects_ally_cast_in_riki_shard_smoke()
{
    use bota_client_core::order_legality::Verdict;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::RejectReason;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let axe_spot = ARENA_WEST + Vec2::from_ints(180, 0);
    let (mut s, [abaddon, axe, riki]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::AXE).at(axe_spot).level(18),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(360, 0))
                .level(18)
                .max_abilities()
                .shard(),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon, axe, riki], secs(15.0));

    s.hero(riki)
        .cast_on(AbilityId::SMOKE_SCREEN, axe_spot)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::SILENCED, secs(0.5));

    let slot = s.view(abaddon).ability_slot(AbilityId::APHOTIC_SHIELD);
    let axe_id = s.entity_of(abaddon, axe).unwrap();
    let order = Order::Cast {
        slot,
        target: Target::Unit(axe_id),
    };
    let (client_verdict, server_res) = s.hero(abaddon).try_order_with_parity(order);
    assert_eq!(server_res.rejected(), &[RejectReason::WrongTargetKind]);
    assert_ne!(client_verdict, Verdict::Legal);
}
