//! Client-vs-server wire order-legality parity suite.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::admission::{UnknownReason, Verdict};
use dotaoss_core::{DEMO_ID, DOTA_ID, HEROES, fountain_pos, map_of, rules::DEMO_LANE_CORNERS};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, EffectId, HERO_ITEM_SLOTS, HeroId, ItemId,
    ItemSlot, Order, RejectReason, RulePreset, RuneKind, SlotId, StatusFlags, TalentSlot, Target,
    Team, UnitKind, Vec2, limits::MAX_QUEUED_ORDERS,
};
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, offset};

#[test]
fn order_legality_disabled_resource_followthrough_and_item_owner_states() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(7)
            .skills(&[(AbilityId::MEAT_HOOK, 4), (AbilityId::ROT, 1)])
            .items([ItemId::BLINK_DAGGER, ItemId::DAGON_2]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .facing_each_other()
    .build();

    let hook = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::Pos(ARENA_EAST),
    };
    let foe_id = s.entity_of(pudge, foe).unwrap();
    let dagon = Order::Use {
        slot: ItemSlot::of::<1>(),
        target: Target::Unit(foe_id),
    };

    assert_eq!(s.hero(pudge).assert_exact_parity(hook), Verdict::Legal);
    assert_eq!(s.hero(pudge).assert_exact_parity(dagon), Verdict::Legal);

    // Zero mana refuses Hook & Dagon with NotEnoughMana on both client and server.
    s.hero(pudge).set_pools(100, 0);
    for ord in [hook, dagon] {
        assert_eq!(
            s.hero(pudge).assert_exact_parity(ord),
            Verdict::Illegal(RejectReason::NotEnoughMana)
        );
    }
    s.hero(pudge).set_pools(100, 100);

    // A stunned hero takes Cast/Use and carries them out when the stun ends; Disarm bars neither;
    // Silence refuses the spell alone, by its own reason; Hex refuses both.
    for (ctrl, expect_cast, expect_item) in [
        (ControlKind::Stun, Verdict::Legal, Verdict::Legal),
        (ControlKind::Disarm, Verdict::Legal, Verdict::Legal),
        (
            ControlKind::Silence,
            Verdict::Illegal(RejectReason::Silenced),
            Verdict::Legal,
        ),
        (
            ControlKind::Hex,
            Verdict::Illegal(RejectReason::Disabled),
            Verdict::Illegal(RejectReason::Disabled),
        ),
    ] {
        s.hero(foe).control(pudge, ctrl, 1.5.s());
        assert_eq!(s.hero(pudge).assert_exact_parity(hook), expect_cast);
        assert_eq!(s.hero(pudge).assert_exact_parity(dagon), expect_item);
        s.advance(1.7.s());
    }

    // Glyph: OnCooldown during pregame, Legal after 3:00 post-horn lockout, OnCooldown after use.
    assert_eq!(
        s.hero(pudge)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Glyph),
        Verdict::Illegal(RejectReason::OnCooldown)
    );
    s.start_game();
    s.advance(181.s());
    assert_eq!(
        s.hero(pudge)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Glyph),
        Verdict::Legal
    );
    s.hero(pudge).glyph();
    assert_eq!(
        s.hero(pudge)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Glyph),
        Verdict::Illegal(RejectReason::OnCooldown)
    );

    // Hook on cooldown refuses cast.
    s.hero(pudge)
        .cast_on(AbilityId::MEAT_HOOK, ARENA_EAST)
        .until_cast();
    assert_eq!(
        s.hero(pudge).assert_exact_parity(hook),
        Verdict::Illegal(RejectReason::OnCooldown)
    );

    // Enemy picking up dropped Dagon II cannot use it (ItemRestricted).
    let drop_at = s.view(pudge).pos;
    s.hero(pudge).stop().drop_item(ItemId::DAGON_2, drop_at);
    let loot_id = s.wait_for_loot(foe, ItemId::DAGON_2, 2.s());
    s.hero(foe).at(offset(drop_at, 40, 0)).take(loot_id);
    s.wait_for_item(foe, ItemId::DAGON_2, 2.s());
    let pudge_id = s.entity_of(foe, pudge).unwrap();
    let dagon_slot = s.view(foe).item_slot(ItemId::DAGON_2);
    assert_eq!(
        s.hero(foe).assert_exact_parity(Order::Use {
            slot: dagon_slot,
            target: Target::Unit(pudge_id),
        }),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
}

#[test]
fn order_legality_taunt_refuses_item_use_put_and_take() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .items([ItemId::IRON_BRANCH, ItemId::IRON_BRANCH])
            .item("item_soul_ring"),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(6)
            .learn(AbilityId::BERSERKERS_CALL, 4),
    ])
    .facing_each_other()
    .build();

    s.hero(pudge).drop_item(ItemId::IRON_BRANCH, ARENA_WEST);
    let loot_id = s.wait_for_loot(pudge, ItemId::IRON_BRANCH, 2.s());
    let sr_slot = s.view(pudge).item_slot("item_soul_ring");
    let br_slot = s.view(pudge).item_slot(ItemId::IRON_BRANCH);

    s.hero(axe).cast(AbilityId::BERSERKERS_CALL).until_cast();
    for order in [
        Order::Use {
            slot: sr_slot,
            target: Target::None,
        },
        Order::Put {
            slot: br_slot,
            target: dotaoss_proto::PutTarget::None,
        },
        Order::Take {
            target: dotaoss_proto::TakeTarget(loot_id),
        },
    ] {
        assert_eq!(
            s.hero(pudge).assert_exact_parity(order),
            Verdict::Illegal(RejectReason::Disabled)
        );
    }
}

#[test]
fn order_legality_leash_refuses_blink_ability_and_item() {
    let (mut s, [qop, slark]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .east(200)
            .level(6)
            .learn(AbilityId::QOP_BLINK, 4)
            .item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::SLARK)
            .at(ARENA_WEST)
            .level(7)
            .learn(AbilityId::POUNCE, 4),
    ])
    .build();

    s.hero(slark).face_toward(qop).cast(AbilityId::POUNCE);
    s.wait_for_effect(qop, EffectId::POUNCE_LEASH, 1.5.s());
    let dest = offset(s.view(qop).pos, 400, 0);
    assert_eq!(
        s.hero(qop).assert_exact_parity(Order::Cast {
            slot: AbilitySlot::of::<1>(),
            target: Target::Pos(dest),
        }),
        Verdict::Illegal(RejectReason::Disabled)
    );
    assert_eq!(
        s.hero(qop).assert_exact_parity(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(dest),
        }),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn order_legality_buyback_shop_sales_scroll_slots_courier_and_shift_queue() {
    let fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(fnt, 150, 150))
            .level(20)
            .gold(5000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    let courier = s.courier(rad).expect("courier");

    // 1. Buyback parity across alive, dead, and on-cooldown; dead hero can learn.
    // (`SeatOrder::Buyback` carries no unit selector, so targeting a courier is unrepresentable.)
    assert_eq!(
        s.hero(rad)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Buyback),
        Verdict::Illegal(RejectReason::HeroAlive)
    );
    s.hero(rad).suicide();
    assert_eq!(
        s.hero(rad)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Buyback),
        Verdict::Legal
    );
    for order in [
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        Order::LearnTalent {
            talent: TalentSlot::of::<0>(),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_eq!(s.hero(rad).assert_exact_parity(order), Verdict::Legal);
        s.hero(rad).order(order);
    }
    s.hero(rad).buyback().suicide();
    assert_eq!(
        s.hero(rad)
            .assert_exact_seat_parity(dotaoss_proto::SeatOrder::Buyback),
        Verdict::Illegal(RejectReason::OnCooldown)
    );
    s.hero(rad).respawn();

    // 2. Courier cannot take a Rune or learn a talent; Hero can take a Rune.
    s.hero(rad).at(ARENA_WEST).demo_rune(RuneKind::Haste);
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    let take_rune = Order::Take {
        target: dotaoss_proto::TakeTarget(rune_id),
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
                talent: TalentSlot::of::<0>(),
            }
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    // 3. Courier has no dedicated TP slot; out-of-range item slots rejected deterministically.
    assert_eq!(
        s.unit(courier).assert_exact_parity(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::TOWN_PORTAL,
        }),
        Verdict::Illegal(RejectReason::EmptySlot)
    );
    s.unit(courier).buy(ItemId::IRON_BRANCH).move_item(
        ItemSlot::new(HERO_ITEM_SLOTS as u8).expect("slot"),
        ItemSlot::of::<0>(),
    );
    assert_eq!(
        s.unit(courier).assert_exact_parity(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::TOWN_PORTAL,
        }),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    // Out-of-range item slots are unrepresentable and fail wire decode.
    assert_eq!(ItemSlot::new(99), None);
    let raw_bad_use = dotaoss_proto::encode_frame_to_vec(&(
        3u8,
        1u32,
        None::<dotaoss_proto::EntityId>,
        (3u8, 99u8, Target::Pos(ARENA_WEST)),
        None::<dotaoss_proto::Tick>,
        dotaoss_proto::QueueMode::Now,
    ))
    .expect("encode bad use");
    assert_eq!(
        dotaoss_proto::decode_payload::<dotaoss_proto::ClientMsg>(
            &raw_bad_use[dotaoss_proto::LEN_PREFIX..]
        ),
        Err(dotaoss_proto::CodecError::Malformed)
    );

    // 4. Shift-queue accepts up to capacity and refuses overflow.
    s.hero(rad).move_to(arena_east(500));
    for i in 0..MAX_QUEUED_ORDERS {
        let ord = Order::Move {
            target: dotaoss_proto::NavTarget::Pos(arena_east(500 + (i as i32) * 10)),
        };
        assert_eq!(
            s.assert_exact_parity(rad, None, ord, dotaoss_proto::QueueMode::Append),
            Verdict::Legal
        );
        s.hero(rad).order_queued(ord);
    }
    let overflow = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(arena_east(800)),
    };
    assert_eq!(
        s.assert_exact_parity(rad, None, overflow, dotaoss_proto::QueueMode::Append),
        Verdict::Illegal(RejectReason::QueueFull)
    );

    // 5. Gem sale is PurchaseHistory Unknown on client, accepted while fresh.
    s.hero(rad)
        .at(offset(fnt, 150, 150))
        .set_gold(5000)
        .buy(ItemId::GEM_OF_TRUE_SIGHT);
    let sell_gem = Order::Sell {
        slot: s.view(rad).item_slot(ItemId::GEM_OF_TRUE_SIGHT),
    };
    assert_eq!(
        s.assert_order_parity(rad, None, sell_gem),
        Verdict::Unknown(UnknownReason::PurchaseHistory)
    );
    s.hero(rad).try_order(sell_gem).expect_accepted();
}

#[test]
fn order_legality_stun_castable_upgrades_scepter_shard_and_talent() {
    for (hero, ability, upgrade) in [
        (HeroId::URSA, AbilityId::URSA_ENRAGE, 0u8),
        (HeroId::TEMPLAR_ASSASSIN, AbilityId::REFRACTION, 1u8),
        (HeroId::TROLL_WARLORD, AbilityId::BATTLE_TRANCE, 2u8),
    ] {
        for upgraded in [false, true] {
            let mut spec = Seat::rad(hero).level(25).learn(ability, 1);
            if upgraded {
                spec = match upgrade {
                    0 => spec.scepter(),
                    1 => spec.shard(),
                    _ => spec.talent(TalentSlot::of::<6>()),
                };
            }
            let (mut s, [rad, dire]) =
                TestServer::arena([spec, Seat::dire(HeroId::PUDGE).at(ARENA_EAST)]).build();
            s.hero(dire).stun(rad, 3.s());
            // The order is taken either way: the upgraded spell goes off within the stun, the other
            // waits for its end.
            s.hero(rad)
                .assert_cast_parity(ability, Target::None, Verdict::Legal);
            s.hero(rad).cast(ability);
            s.advance(500.ms());
            assert_eq!(
                s.view(rad).ability_cooldown_remaining(ability) > Duration::ZERO,
                upgraded,
                "{ability:?}, upgraded: {upgraded}"
            );
            s.advance(3.s());
            assert!(
                s.view(rad).ability_cooldown_remaining(ability) > Duration::ZERO,
                "{ability:?} goes off once the stun is over"
            );
        }
    }
}

#[test]
fn order_legality_huskar_blood_magic_pays_item_costs_with_health() {
    let (mut s, [husk, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR).items([ItemId::FORCE_STAFF, ItemId::DAGON]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    assert_eq!(s.view(husk).mana, 0);
    let (husk_id, foe_id) = (s.view(husk).id, s.entity_of(husk, foe).unwrap());
    for (slot, target) in [
        (ItemSlot::of::<0>(), husk_id),
        (ItemSlot::of::<1>(), foe_id),
    ] {
        assert_eq!(
            s.hero(husk).assert_exact_parity(Order::Use {
                slot,
                target: Target::Unit(target),
            }),
            Verdict::Legal
        );
    }
}

#[test]
fn order_legality_storm_spirit_shard_overload_and_scepter_vortex() {
    let (mut s, [storm]) = TestServer::arena([Seat::rad(HeroId::STORM_SPIRIT)
        .level(6)
        .skills(&[(AbilityId::OVERLOAD, 1), (AbilityId::ELECTRIC_VORTEX, 1)])])
    .build();
    for ab in [AbilityId::OVERLOAD, AbilityId::ELECTRIC_VORTEX] {
        assert!(
            s.hero(storm)
                .check_cast_parity(ab, Target::None)
                .is_illegal()
        );
    }
    s.hero(storm).shard().scepter();
    for ab in [AbilityId::OVERLOAD, AbilityId::ELECTRIC_VORTEX] {
        s.hero(storm)
            .assert_cast_parity(ab, Target::None, Verdict::Legal);
    }
}

#[test]
fn order_legality_travel_boots_targets_and_alchemist_scepter_gift() {
    let (mut s, [alch, ally]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .item(ItemId::TRAVEL_BOOTS)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .build();
    let ally_creep = s.spawn_demo_melee_creep(alch, Team::Radiant, arena_east(300));
    s.hero(alch).refresh_hero(true, true);
    let ally_id = s.entity_of(alch, ally).unwrap();

    // BoT 1: creep legal, hero illegal.
    let tp_to = |id| Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Unit(id),
    };
    assert!(
        !s.assert_order_parity(alch, None, tp_to(ally_creep.id()))
            .is_illegal()
    );
    assert!(
        s.assert_order_parity(alch, None, tp_to(ally_id))
            .is_illegal()
    );

    // Alchemist gifting Scepter to ally is Legal on both client and server.
    assert_eq!(
        s.hero(alch).assert_exact_parity(Order::Use {
            slot: ItemSlot::of::<1>(),
            target: Target::Unit(ally_id),
        }),
        Verdict::Legal
    );
    // BoT 2: targets allied hero legally.
    s.hero(alch).item(ItemId::TRAVEL_BOOTS_2);
    assert!(
        !s.assert_order_parity(alch, None, tp_to(ally_id))
            .is_illegal()
    );
}

#[test]
fn order_legality_hero_demo_free_buy_created_hero_and_dead_panel_cheats() {
    let (mut s, [demo_hero]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats([Seat::rad(HeroId::SHADOW_FIEND).gold(0)])
        .build();
    assert_eq!(s.player(demo_hero).gold(), 0);
    assert_eq!(
        s.hero(demo_hero).assert_exact_parity(Order::Buy {
            item: ItemId::BLINK_DAGGER,
        }),
        Verdict::Legal
    );
    let created = s.spawn_created_hero(demo_hero, HeroId::PUDGE, true, DEMO_LANE_CORNERS[1]);
    assert_eq!(
        s.unit(created).assert_exact_parity(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(DEMO_LANE_CORNERS[2]),
        }),
        Verdict::Legal
    );
    s.hero(demo_hero).suicide();
    for cheat in [
        Cheat::RemoveHero,
        Cheat::MaxAbilities,
        Cheat::UnlearnAbilities,
    ] {
        assert_eq!(
            s.hero(demo_hero).assert_exact_cheat_parity(cheat),
            Verdict::Illegal(RejectReason::HeroDead)
        );
    }
}

#[test]
fn order_legality_meepo_clone_tempest_double_and_primal_split_substitution() {
    let (mut s, [meepo, arc, brew]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(AbilityId::DIVIDED_WE_STAND, 1),
        Seat::rad(HeroId::ARC_WARDEN)
            .offset(0, 200)
            .level(10)
            .learn(AbilityId::TEMPEST_DOUBLE, 1)
            .item("item_arcane_boots"),
        Seat::rad(HeroId::BREWMASTER)
            .offset(0, -200)
            .level(6)
            .learn(AbilityId::PRIMAL_SPLIT, 1),
    ])
    .build();

    let clone = s.require_unit(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id
    });
    for ord in [
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        Order::LearnTalent {
            talent: TalentSlot::of::<0>(),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_eq!(
            s.unit(clone).assert_exact_parity(ord),
            Verdict::Illegal(RejectReason::NotAHero)
        );
    }

    s.hero(arc)
        .cast_on(AbilityId::TEMPEST_DOUBLE, offset(ARENA_WEST, 120, 200))
        .until_cast();
    let double = s.require_unit(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.view(arc).id
    });
    for (ord, reason) in [
        (
            Order::Learn {
                slot: AbilitySlot::of::<0>(),
            },
            RejectReason::NotAHero,
        ),
        (
            Order::Sell {
                slot: ItemSlot::of::<0>(),
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<1>(),
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Put {
                slot: ItemSlot::of::<0>(),
                target: dotaoss_proto::PutTarget::None,
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Disassemble {
                slot: ItemSlot::of::<0>(),
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::SetCombineLock {
                slot: ItemSlot::of::<0>(),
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

    // Brewmaster Primal Split substitutes Brewmaster: hero body refuses orders, Brewling accepts Move.
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    let brewling = s.wait_spawn_within(brew, 1.5.s(), "Brewlings spawn", |u| {
        u.owner == Some(SlotId::new(brew.index() as u8).expect("slot"))
            && u.kind != UnitKind::Courier
            && u.hero.is_none()
    });
    s.hero(brew)
        .try_move_to(ARENA_WEST)
        .expect_rejected(RejectReason::HeroDead);
    s.unit(brewling).try_move_to(ARENA_WEST).expect_accepted();
}

#[test]
fn order_legality_kez_grappling_claw_tree_vs_empty_ground() {
    let open_kez = Vec2::from_ints(7500, 7500);
    let (mut s, [kez]) = TestServer::arena([Seat::rad(HeroId::KEZ)
        .at(open_kez)
        .level(6)
        .learn(AbilityId::GRAPPLING_CLAW, 1)])
    .build();
    let (tree_pos, empty_pos) = (offset(open_kez, 450, 0), offset(open_kez, 100, 0));
    s.plant_tree(kez, tree_pos);
    let claw_tree = Order::Cast {
        slot: AbilitySlot::of::<1>(),
        target: Target::Pos(tree_pos),
    };
    let claw_empty = Order::Cast {
        slot: AbilitySlot::of::<1>(),
        target: Target::Pos(empty_pos),
    };
    assert_eq!(
        s.assert_order_parity(kez, None, claw_tree),
        Verdict::Unknown(UnknownReason::DynamicGround)
    );
    assert_eq!(
        s.server_admission(kez, None, claw_tree, dotaoss_proto::QueueMode::Now),
        Ok(())
    );
    assert_eq!(
        s.server_admission(kez, None, claw_empty, dotaoss_proto::QueueMode::Now),
        Err(RejectReason::WrongTargetKind)
    );
}

#[test]
fn order_legality_every_hero_projected_learnable_slot_is_accepted() {
    for chunk in HEROES.chunks(5) {
        let specs: Vec<Seat> = chunk.iter().map(|h| Seat::rad(h.id).level(6)).collect();
        let (s, handles) = TestServer::builder()
            .arena_defaults()
            .seats_vec(specs)
            .build();
        for (&handle, hero_def) in handles.iter().zip(chunk.iter()) {
            for (idx, ab) in s.view(handle).abilities.iter().enumerate() {
                if hero_def.id == HeroId::MORPHLING && ab.id == AbilityId::ATTRIBUTE_SHIFT_STR {
                    assert_eq!(ab.learnable(), Some(false));
                }
                if ab.learnable() == Some(true) {
                    let ord = Order::Learn {
                        slot: AbilitySlot::new(idx as u8).expect("slot"),
                    };
                    assert_eq!(
                        s.server_admission(handle, None, ord, dotaoss_proto::QueueMode::Now),
                        Ok(()),
                        "hero {:?} slot {idx} ({:?}) projected learnable=true but Order::Learn refused",
                        hero_def.id,
                        ab.id
                    );
                }
            }
        }
    }
}

#[test]
fn client_legality_does_not_certify_attacking_teammate_loot() {
    let (mut s, [axe, am, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_diadem"),
        Seat::rad(HeroId::ANTIMAGE).east(160),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .build();
    s.hero(axe).drop_item("item_diadem", ARENA_WEST);
    let loot_id = s.wait_for_loot(am, "item_diadem", 1.s());
    let (verdict, res) = s.hero(am).try_order_with_parity(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(loot_id),
    });
    res.expect_rejected(RejectReason::WrongTargetKind);
    assert!(
        !verdict.is_legal(),
        "client legality must not certify attacking teammate loot: {verdict:?}"
    );
}

#[test]
fn client_legality_refuses_patrol_while_taunted() {
    let (mut s, [dk, axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT),
        Seat::dire(HeroId::AXE)
            .east(160)
            .learn(AbilityId::BERSERKERS_CALL, 1),
    ])
    .build();
    s.hero(axe).cast(AbilityId::BERSERKERS_CALL).until_cast();
    s.wait_for_status(dk, StatusFlags::TAUNTED, 1.5.s());
    let patrol = Order::Patrol {
        to: offset(s.view(dk).pos, 400, 0),
    };
    let (verdict, res) = s.hero(dk).try_order_with_parity(patrol);
    res.expect_rejected(RejectReason::Disabled);
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
}

#[test]
fn client_order_legality_does_not_certify_legal_when_server_rejects_ally_cast_in_riki_shard_smoke()
{
    let axe_spot = arena_east(180);
    let (mut s, [abaddon, axe, riki]) = TestServer::arena([
        // In cast range of Axe and clear of the smoke, which would silence him.
        Seat::rad(HeroId::ABADDON)
            .east(-280)
            .level(18)
            .max_abilities(),
        Seat::rad(HeroId::AXE).at(axe_spot).level(18),
        Seat::dire(HeroId::RIKI)
            .east(360)
            .level(18)
            .max_abilities()
            .shard(),
    ])
    .passive()
    .build();

    s.hero(riki)
        .cast_on(AbilityId::SMOKE_SCREEN, axe_spot)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::SILENCED, 0.5.s());

    let slot = s.view(abaddon).ability_slot(AbilityId::APHOTIC_SHIELD);
    let axe_id = s.entity_of(abaddon, axe).unwrap();
    let (verdict, res) = s.hero(abaddon).try_order_with_parity(Order::Cast {
        slot,
        target: Target::Unit(axe_id),
    });
    res.expect_rejected(RejectReason::WrongTargetKind);
    assert_ne!(verdict, Verdict::Legal);
}

#[test]
fn ringmaster_souvenir_client_legality_matches_server_rejection_while_muted() {
    use dotaoss_core::admission::Verdict;
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::AbilitySlot;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Order;
    use dotaoss_proto::RejectReason;
    use dotaoss_proto::Target;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [ringmaster, disruptor, lina]) = arena_all([
        Seat::rad(HeroId::RINGMASTER).at(ARENA),
        Seat::dire(HeroId::DISRUPTOR)
            .at(east(200))
            .level(6)
            .learn(AbilityId::STATIC_STORM, 1)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::LINA).at(east(160)),
    ]);
    let is_souvenir = |id| {
        matches!(
            id,
            AbilityId::FUNHOUSE_MIRROR
                | AbilityId::STRONGMAN_TONIC
                | AbilityId::WHOOPEE_CUSHION
                | AbilityId::SUMMON_UNICYCLE
        )
    };
    s.hero(lina).suicide();
    s.wait_until(1.s(), "Ringmaster gets Souvenir", |s| {
        s.view(ringmaster)
            .abilities
            .iter()
            .any(|a| is_souvenir(a.id))
    });
    let (slot, souvenir) = s
        .view(ringmaster)
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            is_souvenir(a.id).then_some((AbilitySlot::new(i as u8).expect("slot"), a.id))
        })
        .unwrap();

    s.hero(disruptor)
        .cast_on(AbilityId::STATIC_STORM, ARENA)
        .until_effect(ringmaster, EffectId::STATIC_STORM);
    let target = match souvenir {
        AbilityId::STRONGMAN_TONIC => Target::Unit(s.view(ringmaster).id),
        _ => Target::None,
    };
    let (verdict, outcome) = s
        .hero(ringmaster)
        .try_order_with_parity(Order::Cast { slot, target });
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
    outcome.expect_rejected(RejectReason::Disabled);
}

#[test]
#[ignore = "pv3 RED: unit_ability_alternate_action emits SelfUnit on 10 abilities rejected as WrongTargetKind across the 128-hero roster (Abaddon Mist Coil, Doom, Marci Dispose/Bodyguard, Tinker Keen Teleport, Earth Spirit Smash/Grip, Riki Scepter Tricks, BH Shard Friendly Shadow, Hoodwink Shard Boomerang)"]
fn ability_alternate_action_never_emits_order_rejected_as_wrong_target_across_all_128_heroes() {
    use dotaoss_core::{
        AlternateAction, numbered_upgrade_options_among, unit_ability_alternate_action,
    };
    use dotaoss_proto::{QueueMode, UpgradeKind};

    let home = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let mut violations: Vec<String> = Vec::new();

    for (mode_name, with_scepter, with_shard) in [
        ("base", false, false),
        ("scepter", true, false),
        ("shard", false, true),
    ] {
        for chunk in HEROES.chunks(5) {
            let specs: Vec<Seat> = chunk
                .iter()
                .map(|h| {
                    let mut seat = Seat::rad(h.id).level(25);
                    if with_scepter {
                        seat = seat.scepter();
                    }
                    if with_shard {
                        seat = seat.shard();
                    }
                    seat
                })
                .collect();
            let (mut s, handles) = TestServer::builder()
                .arena_defaults()
                .seats_vec(specs)
                .build();

            for (&handle, hero_def) in handles.iter().zip(chunk.iter()) {
                // Learn every learnable slot on the bar so abilities are active.
                let slots_len = s.view(handle).abilities.len();
                for idx in 0..slots_len {
                    let slot = AbilitySlot::new(idx as u8).expect("slot");
                    if s.view(handle).abilities[idx].learnable() == Some(true) {
                        drop(s.hero(handle).try_order(Order::Learn { slot }));
                    }
                }
                let upg_options =
                    numbered_upgrade_options_among(s.view(handle).abilities.iter().map(|a| a.id));
                if upg_options > 0 && with_scepter {
                    s.hero(handle).choose_upgrade(UpgradeKind::Scepter, 3);
                }
                if upg_options > 0 && with_shard {
                    s.hero(handle).choose_upgrade(UpgradeKind::Shard, 3);
                }
                s.advance(50.ms());

                let world_view = s.view_of(handle).as_view().clone();
                let unit = s.view(handle);
                for (idx, ab) in unit.abilities.iter().enumerate() {
                    if !unit.ability_visible(ab) || ab.passive {
                        continue;
                    }
                    let Some(alt) = unit_ability_alternate_action(&world_view, &unit, ab) else {
                        continue;
                    };
                    let slot = AbilitySlot::new(idx as u8).expect("slot");
                    let order = match alt {
                        AlternateAction::NoneTarget => Order::Cast {
                            slot,
                            target: Target::None,
                        },
                        AlternateAction::SelfUnit => Order::Cast {
                            slot,
                            target: Target::Unit(unit.id),
                        },
                        AlternateAction::SelfPosition => Order::Cast {
                            slot,
                            target: Target::Pos(unit.pos),
                        },
                        AlternateAction::Fountain => Order::Cast {
                            slot,
                            target: Target::Pos(home),
                        },
                        AlternateAction::ToggleAuto => Order::ToggleAuto { slot },
                        AlternateAction::SwitchMode => continue,
                    };
                    let (cli, srv) = s.order_parity(handle, None, order, QueueMode::Now);
                    let cli_mismatch = cli.is_err();
                    let wrong_target = srv == Err(RejectReason::WrongTargetKind)
                        || matches!(cli, Ok(Verdict::Illegal(RejectReason::WrongTargetKind)));
                    if cli_mismatch || wrong_target {
                        violations.push(format!(
                            "{mode_name} {:?} {:?} alt={alt:?} cli={cli:?} srv={srv:?}",
                            hero_def.id, ab.id
                        ));
                    }
                }
            }
        }
    }

    assert_eq!(
        violations,
        Vec::<String>::new(),
        "unit_ability_alternate_action must never emit an order rejected as WrongTargetKind"
    );
}

#[test]
#[ignore = "pv3 RED: Scepter Enchant Totem and Scepter Cataclysm return alternate_action=None, and client admission rejects Cataclysm Target::Unit(self) as WrongTargetKind"]
fn scepter_enchant_totem_and_cataclysm_advertise_and_admit_self_unit_double_tap() {
    use dotaoss_core::{AlternateAction, unit_ability_alternate_action};
    use dotaoss_proto::{QueueMode, UpgradeKind};

    // 1. Earthshaker + Scepter Enchant Totem: live 7029 rejects NO_TARGET and casts in place on SELF_UNIT.
    {
        let (mut s, [es, _foe]) = TestServer::arena([
            Seat::rad(HeroId::EARTHSHAKER)
                .level(7)
                .learn(AbilityId::ENCHANT_TOTEM, 4)
                .scepter(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        let wv = s.view_of(es).as_view().clone();
        let u = s.view(es);
        let (idx, ab) = u
            .abilities
            .iter()
            .enumerate()
            .find(|(_, a)| a.id == AbilityId::ENCHANT_TOTEM)
            .expect("enchant totem slot");
        let slot = AbilitySlot::new(idx as u8).expect("slot");

        assert_eq!(
            unit_ability_alternate_action(&wv, &u, ab),
            Some(AlternateAction::SelfUnit),
            "Scepter Enchant Totem double-tap must resolve to SelfUnit"
        );
        let no_tgt = Order::Cast {
            slot,
            target: Target::None,
        };
        assert_eq!(
            s.assert_order_parity(es, None, no_tgt),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        let self_unit = Order::Cast {
            slot,
            target: Target::Unit(u.id),
        };
        assert_eq!(s.assert_order_parity(es, None, self_unit), Verdict::Legal);
        s.hero(es).order(self_unit);
        s.advance(700.ms());
        s.observe(es)
            .has_effect(EffectId::ENCHANT_TOTEM)
            .assert_true();
    }

    // 2. Invoker + Scepter option 3 Sun Strike (Cataclysm): double-tap must resolve to SelfUnit
    //    and be admitted by both client and server.
    {
        let (mut s, [inv, _foe]) = TestServer::arena([
            Seat::rad(HeroId::INVOKER)
                .level(25)
                .skills(&[
                    (AbilityId::QUAS, 7),
                    (AbilityId::WEX, 7),
                    (AbilityId::EXORT, 7),
                ])
                .scepter(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(inv).choose_upgrade(UpgradeKind::Scepter, 3);
        for orb in [AbilityId::EXORT; 3] {
            s.hero(inv).cast(orb);
            s.advance(100.ms());
        }
        s.hero(inv).cast(AbilityId::INVOKE);
        s.advance(100.ms());

        let wv = s.view_of(inv).as_view().clone();
        let u = s.view(inv);
        let (idx, ab) = u
            .abilities
            .iter()
            .enumerate()
            .find(|(_, a)| a.id == AbilityId::SUN_STRIKE)
            .expect("sun strike invoked");
        let slot = AbilitySlot::new(idx as u8).expect("slot");

        assert_eq!(
            unit_ability_alternate_action(&wv, &u, ab),
            Some(AlternateAction::SelfUnit),
            "Invoker Scepter option 3 Sun Strike double-tap must resolve to SelfUnit (Cataclysm)"
        );
        let cataclysm = Order::Cast {
            slot,
            target: Target::Unit(u.id),
        };
        assert_eq!(
            s.server_admission(inv, None, cataclysm, QueueMode::Now),
            Ok(())
        );
        assert_eq!(s.assert_order_parity(inv, None, cataclysm), Verdict::Legal);
    }
}

#[test]
#[ignore = "pv3 RED: effective_targeting disagrees with live 7029 on Underlord base Firestorm, Luna Scepter Eclipse, Lich Scepter Sinister Gaze, Legion Scepter Press the Attack, and Warlock Shard Upheaval"]
fn scepter_and_shard_targeting_contract_matches_live_7029() {
    use dotaoss_core::{AlternateAction, unit_ability_alternate_action};
    use dotaoss_proto::QueueMode;

    // 1. Underlord base Firestorm (no Shard): POINT|AOE only -> rejects Target::Unit(self), alt=None.
    {
        let (mut s, [ul, _foe]) = TestServer::arena([
            Seat::rad(HeroId::ABYSSAL_UNDERLORD)
                .level(7)
                .learn(AbilityId::FIRESTORM, 4),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        let wv = s.view_of(ul).as_view().clone();
        let u = s.view(ul);
        let ul_id = u.id;
        let (idx, ab) = u
            .abilities
            .iter()
            .enumerate()
            .find(|(_, a)| a.id == AbilityId::FIRESTORM)
            .unwrap();
        let slot = AbilitySlot::new(idx as u8).unwrap();
        assert_eq!(unit_ability_alternate_action(&wv, &u, ab), None);
        assert_eq!(
            s.assert_order_parity(
                ul,
                None,
                Order::Cast {
                    slot,
                    target: Target::Unit(ul_id),
                }
            ),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        // With Shard: UNIT|POINT|AOE -> accepts Target::Unit(self).
        s.hero(ul).shard();
        s.advance(100.ms());
        assert_eq!(
            s.server_admission(
                ul,
                None,
                Order::Cast {
                    slot,
                    target: Target::Unit(ul_id),
                },
                QueueMode::Now,
            ),
            Ok(())
        );
    }

    // 2. Luna Scepter Eclipse: live 7029 is UNIT|POINT|AOE (NO NO_TARGET) -> alt=SelfUnit, Target::None rejected.
    {
        let (s, [luna, _foe]) = TestServer::arena([
            Seat::rad(HeroId::LUNA)
                .level(18)
                .skills(&[(AbilityId::LUCENT_BEAM, 4), (AbilityId::ECLIPSE, 3)])
                .scepter(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        let wv = s.view_of(luna).as_view().clone();
        let u = s.view(luna);
        let (idx, ab) = u
            .abilities
            .iter()
            .enumerate()
            .find(|(_, a)| a.id == AbilityId::ECLIPSE)
            .unwrap();
        let slot = AbilitySlot::new(idx as u8).unwrap();
        assert_eq!(
            unit_ability_alternate_action(&wv, &u, ab),
            Some(AlternateAction::SelfUnit)
        );
        assert_eq!(
            s.assert_order_parity(
                luna,
                None,
                Order::Cast {
                    slot,
                    target: Target::None,
                }
            ),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
    }

    // 3. Lich Scepter Sinister Gaze: live 7029 is POINT|AOE only -> Target::Unit(foe) rejected.
    {
        let (s, [lich, foe]) = TestServer::arena([
            Seat::rad(HeroId::LICH)
                .level(7)
                .learn(AbilityId::SINISTER_GAZE, 4)
                .scepter(),
            Seat::dire(HeroId::AXE).east(400),
        ])
        .passive()
        .build();
        let foe_id = s.entity_of(lich, foe).unwrap();
        let u = s.view(lich);
        let idx = u
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::SINISTER_GAZE)
            .unwrap();
        let slot = AbilitySlot::new(idx as u8).unwrap();
        assert_eq!(
            s.assert_order_parity(
                lich,
                None,
                Order::Cast {
                    slot,
                    target: Target::Unit(foe_id),
                }
            ),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
    }

    // 4. Legion Commander Scepter Press the Attack: live 7029 is POINT|AOE|CAN_SELF_CAST -> alt=SelfPosition.
    {
        let (s, [lc, _foe]) = TestServer::arena([
            Seat::rad(HeroId::LEGION_COMMANDER)
                .level(7)
                .learn(AbilityId::PRESS_THE_ATTACK, 4)
                .scepter(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        let wv = s.view_of(lc).as_view().clone();
        let u = s.view(lc);
        let ab = u
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::PRESS_THE_ATTACK)
            .unwrap();
        assert_eq!(
            unit_ability_alternate_action(&wv, &u, ab),
            Some(AlternateAction::SelfPosition)
        );
    }
}
