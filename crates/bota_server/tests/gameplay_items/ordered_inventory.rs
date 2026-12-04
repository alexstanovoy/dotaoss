//! Dependent inventory transactions use the inventory left by earlier orders
//! in the same tick, through the server's delayed-order and side-view path.
use bota_proto::{Cheat, ItemId, ItemSlot, Order, OutgoingOrder, ServerMsg, Team, WorldView};
use bota_server::{game::OrderDelay, local::LocalMatch};

fn game() -> LocalMatch {
    let cfg = crate::common::solo_mid_config(&[Team::Radiant]);
    LocalMatch::new(&cfg, &[OrderDelay::NONE])
        .expect("a real match")
        .0
}

fn step(game: &mut LocalMatch, orders: &[Order]) -> Vec<ServerMsg> {
    let tick = game.tick();
    let given: Vec<_> = orders
        .iter()
        .enumerate()
        .map(|(index, order)| OutgoingOrder {
            seq: tick * 32 + index as u32,
            unit: None,
            order: *order,
            seen: tick,
            queue: false,
        })
        .collect();
    game.step(&[&given]).expect("one server tick").remove(0)
}

fn snapshot(messages: &[ServerMsg]) -> &WorldView {
    messages
        .iter()
        .find_map(|m| {
            if let ServerMsg::Snapshot { view } = m {
                Some(view)
            } else {
                None
            }
        })
        .expect("a snapshot")
}

#[test]
fn two_dependent_inventory_swaps_in_one_server_tick_both_apply_in_order() {
    let mut game = game();
    step(
        &mut game,
        &[Order::Cheat {
            cheat: Cheat::Item {
                item: ItemId::CIRCLET,
            },
        }],
    );
    let tick = game.tick();
    let messages = step(
        &mut game,
        &[
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(6),
            },
            Order::Swap {
                from: ItemSlot(6),
                to: ItemSlot(1),
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { seq, reason } = m {
                Some((*seq, *reason))
            } else {
                None
            }
        })
        .collect();
    assert!(
        refusals.is_empty(),
        "both dependent transactions must be accepted: {refusals:?}"
    );
    let view = snapshot(&messages);
    assert_eq!(view.tick, tick + 1, "both swaps apply on one tick");
    let hero = view
        .unit(view.players[0].unit.expect("hero"))
        .expect("own hero");
    assert!(hero.items[0].is_none(), "first swap emptied the source");
    assert!(hero.items[6].is_none(), "second swap emptied the backpack");
    assert_eq!(
        hero.items[1].map(|i| i.id),
        Some(ItemId::CIRCLET),
        "second swap sees what the first deposited"
    );
}

#[test]
fn an_invalid_later_transaction_is_refused_against_the_updated_inventory() {
    let mut game = game();
    step(
        &mut game,
        &[Order::Cheat {
            cheat: Cheat::Item {
                item: ItemId::CIRCLET,
            },
        }],
    );
    let messages = step(
        &mut game,
        &[
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(6),
            },
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(1),
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(refusals, vec![bota_proto::RejectReason::EmptySlot]);
    let view = snapshot(&messages);
    let hero = view
        .unit(view.players[0].unit.expect("hero"))
        .expect("hero");
    assert_eq!(hero.items[6].map(|i| i.id), Some(ItemId::CIRCLET));
    assert!(hero.items[0].is_none());
    assert!(hero.items[1].is_none());
}

#[test]
fn deferred_inventory_validation_still_rejects_foreign_units_and_invalid_slots() {
    let mut game = game();
    let tick = game.tick();
    let foreign = OutgoingOrder {
        seq: tick * 32,
        unit: Some(bota_proto::EntityId {
            idx: u32::MAX,
            generation: 0,
        }),
        order: Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot(6),
        },
        seen: tick,
        queue: false,
    };
    let replies = game.step(&[&[foreign]]).expect("foreign request answered");
    assert!(replies[0].iter().any(|m| matches!(
        m,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::NotYourUnit,
            ..
        }
    )));
    let messages = step(
        &mut game,
        &[Order::Swap {
            from: ItemSlot(255),
            to: ItemSlot(0),
        }],
    );
    assert!(messages.iter().any(|m| matches!(
        m,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::EmptySlot,
            ..
        }
    )));
}

#[test]
fn same_tick_purchases_cannot_spend_the_same_gold_twice() {
    let mut game = game();
    let messages = step(
        &mut game,
        &[
            Order::Buy {
                item: ItemId::BOOTS,
            },
            Order::Buy {
                item: ItemId::BOOTS,
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        refusals,
        vec![bota_proto::RejectReason::NotEnoughGold],
        "the second purchase is checked after the first spends gold"
    );
    let view = snapshot(&messages);
    let hero = view
        .unit(view.players[0].unit.expect("hero"))
        .expect("hero");
    assert_eq!(
        hero.items
            .iter()
            .flatten()
            .filter(|i| i.id == ItemId::BOOTS)
            .count(),
        1
    );
}

#[test]
fn buying_then_using_the_new_item_in_the_same_tick_checks_the_updated_bag() {
    let mut game = game();
    step(
        &mut game,
        &[Order::Cheat {
            cheat: Cheat::Gold { amount: 10000 },
        }],
    );
    let hero = game.hero_of(0).expect("hero");
    game.world_mut().mana.get_mut(hero).expect("mana").mana = bota_proto::Fixed::from_int(65);
    let messages = step(
        &mut game,
        &[
            Order::Buy {
                item: ItemId::MANGO,
            },
            Order::Use {
                slot: ItemSlot(0),
                target: bota_proto::Target::None,
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert!(
        refusals.is_empty(),
        "the newly filled slot is usable: {refusals:?}"
    );
    let view = snapshot(&messages);
    let hero = view
        .unit(view.players[0].unit.expect("hero"))
        .expect("hero");
    assert!(
        hero.items[0].is_none(),
        "the admitted use really consumes the newly bought Mango"
    );
    assert!(hero.mana > 65, "the Mango restores mana");
}

#[test]
fn buying_intelligence_then_casting_checks_the_updated_mana_pool() {
    let mut game = game();
    step(
        &mut game,
        &[
            Order::Cheat {
                cheat: Cheat::Gold { amount: 10000 },
            },
            Order::Learn {
                slot: bota_proto::AbilitySlot(0),
            },
        ],
    );
    let hero = game.hero_of(0).expect("hero");
    game.world_mut().mana.get_mut(hero).expect("mana").mana = bota_proto::Fixed::from_int(65);
    let messages = step(
        &mut game,
        &[
            Order::Buy {
                item: ItemId::STAFF_OF_WIZARDRY,
            },
            Order::Cast {
                slot: bota_proto::AbilitySlot(0),
                target: bota_proto::Target::None,
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert!(
        refusals.is_empty(),
        "the staff raises the current mana pool before the cast check: {refusals:?}"
    );
    let view = snapshot(&messages);
    assert!(
        view.unit(view.players[0].unit.expect("hero"))
            .expect("hero")
            .cast
            .is_some(),
        "the cast starts using the updated stats"
    );
}

#[test]
fn swapping_then_dropping_the_new_slot_in_the_same_tick_uses_the_updated_inventory() {
    let mut game = game();
    step(
        &mut game,
        &[Order::Cheat {
            cheat: Cheat::Item {
                item: ItemId::CIRCLET,
            },
        }],
    );
    let messages = step(
        &mut game,
        &[
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(1),
            },
            Order::Put {
                slot: ItemSlot(1),
                target: bota_proto::Target::None,
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert!(
        refusals.is_empty(),
        "the drop sees the filled destination: {refusals:?}"
    );
    let view = snapshot(&messages);
    let hero = view
        .unit(view.players[0].unit.expect("hero"))
        .expect("hero");
    assert!(hero.items[0].is_none());
    assert!(hero.items[1].is_none());
    assert_eq!(
        view.loot.len(),
        1,
        "the ordered drop really reaches the ground"
    );
}

#[test]
fn learning_an_ability_then_casting_it_in_the_same_tick_succeeds() {
    let mut game = game();
    let messages = step(
        &mut game,
        &[
            Order::Learn {
                slot: bota_proto::AbilitySlot(0),
            },
            Order::Cast {
                slot: bota_proto::AbilitySlot(0),
                target: bota_proto::Target::None,
            },
        ],
    );
    let refusals: Vec<_> = messages
        .iter()
        .filter_map(|m| {
            if let ServerMsg::OrderRejected { reason, .. } = m {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert!(
        refusals.is_empty(),
        "same-tick Learn + Cast must defer Cast check until after Learn applies: {refusals:?}"
    );
    let view = snapshot(&messages);
    assert!(
        view.unit(view.players[0].unit.expect("hero"))
            .expect("hero")
            .cast
            .is_some(),
        "the newly learned ability starts casting on the same tick"
    );
}

#[test]
fn ejecting_from_stash_drops_the_item_at_home_while_the_hero_is_away() {
    use bota_client_core::order_legality::{OrderContext, Verdict};
    use bota_core::{DOTA_ID, at_home_shop, map_of, rules};
    use bota_proto::{EntityId, RejectReason, Vec2, decode_payload};

    let cfg = crate::common::match_config(DOTA_ID, &[Team::Radiant]);
    let (mut game, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a Dota match");
    let shop = game.world().shop_geometry();
    let messages = step(
        &mut game,
        &[
            Order::Cheat {
                cheat: Cheat::Teleport {
                    at: Vec2::from_ints(8000, 5000),
                },
            },
            Order::Buy {
                item: ItemId::CIRCLET,
            },
        ],
    );
    let before = snapshot(&messages);
    let hero = before.players[0].unit.expect("hero handle");
    let at = before.unit(hero).expect("own hero").pos;
    let gold = before.players[0].gold;
    assert!(!at_home_shop(&shop, Team::Radiant, at));
    let stash = before.players[0].stash.as_ref().expect("own stash");
    assert_eq!(stash[0].map(|item| item.id), Some(ItemId::CIRCLET));
    assert!(before.loot.is_empty());

    // Postcard order 24 appends immediately after Patrol. The slot is the first
    // physical stash position, in the same numbering as Swap.
    let slot = (rules::INVENTORY_SLOTS + rules::BACKPACK_SLOTS) as u8;
    let order = decode_payload::<Order>(&[24, slot]).expect("wire v2 can name a stash ejection");
    let legality = |view: &WorldView, unit, order| {
        OrderContext::new(
            view,
            &view.players[0],
            map_of(DOTA_ID),
            cfg.rules,
            cfg.catalogue,
            cfg.cheats,
        )
        .check(unit, order, false)
    };
    assert_eq!(
        order,
        Order::EjectFromStash {
            slot: ItemSlot(slot)
        }
    );
    assert_eq!(legality(before, None, order), Verdict::Legal);
    let foreign = EntityId {
        idx: u32::MAX,
        generation: 0,
    };
    assert_eq!(
        legality(before, Some(foreign), order),
        Verdict::Illegal(RejectReason::NotYourUnit)
    );
    assert_eq!(
        legality(before, None, Order::EjectFromStash { slot: ItemSlot(0) }),
        Verdict::Illegal(RejectReason::NotInBag)
    );

    let messages = step(&mut game, &[order, order]);
    let refused: Vec<_> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMsg::OrderRejected { reason, .. } => Some(*reason),
            _ => None,
        })
        .collect();
    assert_eq!(refused, [RejectReason::EmptySlot]);

    let after = snapshot(&messages);
    assert_eq!(after.unit(hero).expect("own hero").pos, at);
    assert_eq!(after.players[0].gold, gold);
    assert_eq!(
        legality(after, None, order),
        Verdict::Illegal(RejectReason::EmptySlot)
    );
    assert!(after.players[0].stash.as_ref().expect("own stash")[0].is_none());
    let [loot] = after.loot.as_slice() else {
        panic!("one stack falls from the stash, got {:?}", after.loot);
    };
    assert_eq!(loot.item, ItemId::CIRCLET);
    assert!(at_home_shop(&shop, Team::Radiant, loot.pos));

    // A purchase earlier in the same packet fills the stash before admission
    // checks the dependent eject request.
    let messages = step(
        &mut game,
        &[
            Order::Buy {
                item: ItemId::IRON_BRANCH,
            },
            order,
        ],
    );
    assert!(
        !messages
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { .. }))
    );
    let after = snapshot(&messages);
    assert!(after.players[0].stash.as_ref().expect("own stash")[0].is_none());
    let mut items: Vec<_> = after.loot.iter().map(|loot| loot.item).collect();
    items.sort_unstable();
    let mut expected = [ItemId::CIRCLET, ItemId::IRON_BRANCH];
    expected.sort_unstable();
    assert_eq!(items, expected);
}
