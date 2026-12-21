use crate::support;
use dotaoss_lua::{BotSeat, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, Order, ServerMsg, SlotId, Team};

#[test]
fn purchase_failures_report_missing_names_gold_and_received_stock_without_orders() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let gold = sessions[0]
        .own_player()
        .expect("player")
        .gold
        .expect("gold");
    let expensive = dotaoss_core::Catalogue::FULL
        .sold_items()
        .filter_map(dotaoss_core::item_def)
        .find(|item| item.cost > gold)
        .expect("expensive item");
    let mut sold_out = "";
    support::advance(&mut sessions[0], |view| {
        let stock = view
            .stock
            .iter_mut()
            .find(|stock| stock.team == Team::Radiant)
            .expect("stock");
        stock.left = 0;
        sold_out = dotaoss_core::item_def(stock.item).expect("stock item").key;
    });
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('missing_item')==PURCHASE_ITEM_INVALID_ITEM_NAME,'invalid name result') assert(b:ActionImmediate_PurchaseItem('{}')==PURCHASE_ITEM_INSUFFICIENT_GOLD,'insufficient gold result') assert(b:ActionImmediate_PurchaseItem('{}')==PURCHASE_ITEM_OUT_OF_STOCK,'out of stock result') end",
        expensive.key, sold_out
    );
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "purchase_refusals",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        !turn.bots[0]
            .orders
            .iter()
            .any(|issued| matches!(issued.unit_order().cloned(), Some(Order::Buy { .. })))
    );
}

#[test]
fn town_portal_and_stash_slots_resolve_without_becoming_active_bag_slots() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let scroll = crate::support::issue(
        &mut sessions[0],
        dotaoss_client::IssuedOrder::hero(Order::Buy {
            item: dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
        }),
    );
    let streams = local.step(&[&[scroll], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    for _ in 0..180 {
        let order = crate::support::issue(
            &mut sessions[0],
            dotaoss_client::IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9216, 9216)),
            }),
        );
        let streams = local.step(&[&[order], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    let item = dotaoss_core::item_by_key("item_branches").expect("item");
    let buy = crate::support::issue(
        &mut sessions[0],
        dotaoss_client::IssuedOrder::hero(Order::Buy { item }),
    );
    let streams = local.step(&[&[buy], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "scroll_slot", b"function Think() local b=GetBot() local s=b:GetItemInSlot(15) assert(s~=nil and s:GetName()=='item_tpscroll') local stash=b:GetItemInSlot(9) assert(stash~=nil and stash:GetName()=='item_branches' and not stash:IsFullyCastable()) assert(b:GetItemInSlot(-1)==nil and b:GetItemInSlot(16)==nil) end").expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn purchases_in_one_think_reserve_gold_before_reporting_success() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let gold = sessions[0]
        .own_player()
        .expect("player")
        .gold
        .expect("gold");
    let item = dotaoss_core::Catalogue::FULL
        .sold_items()
        .filter_map(dotaoss_core::item_def)
        .find(|item| {
            item.components.is_empty()
                && !item.secret_shop
                && item.stock.is_none()
                && item.cost > gold / 2
                && item.cost <= gold
        })
        .expect("one affordable item");
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('{}')==PURCHASE_ITEM_SUCCESS) assert(b:GetGold()=={},'projected gold') assert(b:ActionImmediate_PurchaseItem('{}')==PURCHASE_ITEM_INSUFFICIENT_GOLD,'second purchase must reserve gold') end",
        item.key,
        gold - item.cost,
        item.key
    );
    let turn = run_script(&sessions[0], source.as_bytes());
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
    let orders: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|issued| crate::support::issue(&mut sessions[0], issued.clone()))
        .collect();
    let streams = local.step(&[&orders, &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    assert_eq!(
        sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .filter(|held| held.id == item.id)
            .count(),
        1
    );
}

#[test]
fn purchases_in_one_think_reserve_the_last_public_stock_unit() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut item = "";
    support::advance(&mut sessions[0], |view| {
        let stock = view
            .stock
            .iter_mut()
            .find(|stock| stock.team == Team::Radiant)
            .expect("stock");
        stock.left = 1;
        item = dotaoss_core::item_def(stock.item).expect("item").key;
    });
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('{item}')==PURCHASE_ITEM_SUCCESS) assert(b:ActionImmediate_PurchaseItem('{item}')==PURCHASE_ITEM_OUT_OF_STOCK,'last stock is reserved') end"
    );
    let turn = run_script(&sessions[0], source.as_bytes());
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
}

#[test]
fn purchases_in_one_think_reserve_the_last_inventory_space() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let branches = dotaoss_core::item_by_key("item_branches").expect("item");
    let buy = crate::support::issue(
        &mut sessions[0],
        dotaoss_client::IssuedOrder::hero(Order::Buy { item: branches }),
    );
    let streams = local.step(&[&[buy], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    support::advance(&mut sessions[0], |view| {
        let unit = view
            .units
            .iter_mut()
            .find(|unit| unit.owner == Some(SlotId::of::<0>()) && unit.hero.is_some())
            .expect("hero");
        let item = unit.items[0];
        unit.items = vec![item; 9];
        unit.items[8] = None;
        if let Some(courier) = view.units.iter_mut().find(|u| {
            u.kind == dotaoss_proto::UnitKind::Courier && u.owner == Some(SlotId::of::<0>())
        }) {
            courier.items = vec![item; dotaoss_proto::limits::COURIER_ITEM_SLOTS];
        }
        view.players
            .iter_mut()
            .find(|player| player.slot == SlotId::of::<0>())
            .expect("player")
            .stash = Some(vec![item; 6]);
    });
    let turn = run_script(&sessions[0], b"function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('item_branches')==PURCHASE_ITEM_SUCCESS) assert(b:ActionImmediate_PurchaseItem('item_branches')==PURCHASE_ITEM_OUT_OF_STOCK,'last slot is reserved') end");
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
}

#[test]
fn a_callback_error_keeps_its_purchase_reserved_for_the_allied_bot() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let mut item = "";
    support::advance(&mut sessions[0], |view| {
        let stock = view
            .stock
            .iter_mut()
            .find(|stock| stock.team == Team::Radiant)
            .expect("stock");
        stock.left = 1;
        item = dotaoss_core::item_def(stock.item).expect("item").key;
    });
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[
            BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            },
            BotSeat {
                slot: SlotId::of::<2>(),
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    )
    .expect("team");
    let failing = format!(
        "function Think() assert(GetBot():ActionImmediate_PurchaseItem('{item}')==PURCHASE_ITEM_SUCCESS) error('cancel purchase turn') end"
    );
    let allied = format!(
        "function Think() assert(GetBot():ActionImmediate_PurchaseItem('{item}')==PURCHASE_ITEM_OUT_OF_STOCK,'issued purchase stays reserved') end"
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "failed_purchase",
        failing.as_bytes(),
    )
    .expect("script");
    lua.add_script(
        SlotId::of::<2>(),
        ScriptKind::Takeover,
        "allied_purchase",
        allied.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    assert_eq!(turn.failures.len(), 1);
    assert!(
        turn.failures[0]
            .error
            .to_string()
            .contains("cancel purchase turn")
    );
    assert_eq!(turn.bots[0].orders.len(), 1);
    assert!(turn.bots[1].orders.is_empty());
}

fn run_script(session: &dotaoss_bot_sdk::BotSession, source: &[u8]) -> dotaoss_lua::TeamTurn {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "shop", source)
        .expect("script");
    lua.think(session).expect("think")
}

fn down_shopper(
    reincarnating: bool,
) -> (
    dotaoss_world::local::LocalMatch,
    Vec<dotaoss_bot_sdk::BotSession>,
) {
    use dotaoss_proto::{AbilityId, AbilitySlot, Cheat, ItemId, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let courier = sessions[0].own_courier().expect("owned courier").clone();
    let take_stash_slot = AbilitySlot::new(
        courier
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::TAKE_STASH)
            .expect("courier take stash slot") as u8,
    )
    .expect("slot");
    // Teleport away from fountain so Buy goes to stash.
    // Put Aegis in main inventory slot 0 first when reincarnating (backpack Aegis does not trigger),
    // then fill 8 remaining slots with Quelling Blades so exactly 1 carried slot is open after death.
    let mut setup_cheats = vec![
        Cheat::CreepSpawning { on: false },
        Cheat::Gold {
            amount: dotaoss_proto::CheatGold::of::<25_000>(),
        },
        Cheat::Teleport {
            at: support::OPEN_MID,
        },
    ];
    if reincarnating {
        setup_cheats.push(Cheat::Item {
            item: ItemId::AEGIS,
        });
    }
    for _ in 0..8 {
        setup_cheats.push(Cheat::Item {
            item: ItemId::QUELLING_BLADE,
        });
    }
    support::apply_cheats(&mut local, &mut sessions, 0, &setup_cheats);
    // Fill courier (9 slots) via stash purchases + TakeStash, then fill stash (6 slots).
    let buy_n = |local: &mut dotaoss_world::local::LocalMatch,
                 sessions: &mut [dotaoss_bot_sdk::BotSession],
                 count: usize| {
        let orders: Vec<_> = (0..count)
            .map(|_| {
                dotaoss_client::IssuedOrder::hero(Order::Buy {
                    item: ItemId::QUELLING_BLADE,
                })
            })
            .collect();
        support::step_issued(local, sessions, 0, &orders);
    };
    let take_stash = |local: &mut dotaoss_world::local::LocalMatch,
                      sessions: &mut [dotaoss_bot_sdk::BotSession]| {
        support::step_issued(
            local,
            sessions,
            0,
            &[dotaoss_client::IssuedOrder::courier(
                courier.id,
                Order::Cast {
                    slot: take_stash_slot,
                    target: Target::None,
                },
            )],
        );
    };
    buy_n(&mut local, &mut sessions, 6);
    take_stash(&mut local, &mut sessions);
    buy_n(&mut local, &mut sessions, 3);
    take_stash(&mut local, &mut sessions);
    buy_n(&mut local, &mut sessions, 6);
    support::set_gold(&mut local, &mut sessions, 0, 10_000);
    support::apply_cheats(&mut local, &mut sessions, 0, &[Cheat::Suicide]);
    assert!(sessions[0].own_hero().is_none());
    let player = sessions[0].own_player().expect("player");
    assert!(!player.respawn_left.is_zero());
    let kit = player.kit.as_ref().expect("private saved kit");
    assert_eq!(kit.reincarnating, reincarnating);
    assert_eq!(
        kit.items.iter().filter(|slot| slot.is_none()).count(),
        1,
        "exactly one carried slot is empty"
    );
    assert!(
        player
            .stash
            .as_ref()
            .expect("stash")
            .iter()
            .all(Option::is_some)
    );
    (local, sessions)
}

#[test]
fn normal_respawn_purchases_reserve_the_saved_kit_before_reporting_success() {
    use dotaoss_proto::{EventKind, ItemId};
    let (mut local, mut sessions) = down_shopper(false);
    let gold = sessions[0]
        .own_player()
        .expect("player")
        .gold
        .expect("gold");
    let price = 500; // item_boots ItemCost
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('item_boots')==PURCHASE_ITEM_SUCCESS,'normal respawn receives purchases in its saved kit') assert(b:GetGold()=={}) assert(b:ActionImmediate_PurchaseItem('item_boots')==PURCHASE_ITEM_OUT_OF_STOCK,'the saved kit slot is reserved') assert(b:GetGold()=={}) end",
        gold - price,
        gold - price
    );
    let turn = run_script(&sessions[0], source.as_bytes());
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
    assert!(matches!(
        turn.bots[0].orders[0].unit_order().cloned(),
        Some(Order::Buy {
            item: ItemId::BOOTS
        })
    ));
    let orders: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|issued| crate::support::issue(&mut sessions[0], issued.clone()))
        .collect();
    let streams = local.step(&[&orders, &[]]).expect("real server purchase");
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { .. }))
    );
    assert!(streams[0].iter().any(|message| matches!(message,
        ServerMsg::Tick(rec) if rec.events.iter().any(|event| matches!(event,
            EventKind::ItemBought { item: ItemId::BOOTS, .. })))));
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let player = sessions[0].own_player().expect("player");
    assert_eq!(player.gold, Some(gold - price));
    assert_eq!(
        player
            .kit
            .as_ref()
            .expect("still respawning")
            .items
            .last()
            .and_then(Option::as_ref)
            .map(|item| item.id),
        Some(ItemId::BOOTS)
    );
    assert!(
        player
            .stash
            .as_ref()
            .expect("stash")
            .iter()
            .flatten()
            .all(|item| item.id == ItemId::QUELLING_BLADE)
    );
}

#[test]
fn reincarnation_does_not_grant_the_saved_kit_purchase_space() {
    let (_, sessions) = down_shopper(true);
    let gold = sessions[0]
        .own_player()
        .expect("player")
        .gold
        .expect("gold");
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('item_boots')==PURCHASE_ITEM_OUT_OF_STOCK,'reincarnation still needs room in the stash') assert(b:GetGold()=={gold}) end"
    );
    let turn = run_script(&sessions[0], source.as_bytes());
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.is_empty());
}

#[test]
fn respawning_without_a_shop_does_not_allow_secret_shop_purchases() {
    let (_, sessions) = down_shopper(false);
    let gold = sessions[0]
        .own_player()
        .expect("player")
        .gold
        .expect("gold");
    let source = format!(
        "function Think() local b=GetBot() assert(b:ActionImmediate_PurchaseItem('item_demon_edge')==PURCHASE_ITEM_NOT_AT_SECRET_SHOP,'the saved kit is not a physical carrier') assert(b:GetGold()=={gold}) end"
    );
    let turn = run_script(&sessions[0], source.as_bytes());
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.is_empty());
}

#[test]
fn an_item_no_shop_sells_returns_the_disallowed_item_id_and_issues_no_order() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let unsold = (0..dotaoss_core::ITEM_COUNT as u16)
        .map(dotaoss_proto::ItemId)
        .filter(|item| dotaoss_core::Catalogue::FULL.sold(*item).is_none())
        .find_map(dotaoss_core::item_def)
        .expect("a registered item no shop sells");
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    let source = format!(
        "function Think() assert(GetBot():ActionImmediate_PurchaseItem('{}')==PURCHASE_ITEM_DISALLOWED_ITEM) end",
        unsold.key
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "unsold_purchase",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.is_empty(), "{:?}", turn.bots[0].orders);
}

fn purchase_result(session: &dotaoss_bot_sdk::BotSession, key: &str, expected: &str) {
    let source = format!(
        "function Think() assert(GetBot():ActionImmediate_PurchaseItem('{key}')=={expected}, 'purchase result') end"
    );
    let turn = run_script(session, source.as_bytes());
    support::assert_ran_clean(&turn);
}

/// Build 6997 Bloodslinger consumes a stocked Blood Grenade: an empty grenade shelf stops it.
#[test]
fn a_recipe_waits_for_the_stock_of_each_component_it_buys() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let bloodslinger = dotaoss_core::item_by_key("item_bloodslinger").expect("Bloodslinger");
    let grenade = dotaoss_proto::ItemId::BLOOD_GRENADE;
    assert!(dotaoss_core::purchase_parts(bloodslinger, &[], None).contains(&grenade));
    support::advance(&mut sessions[0], |view| {
        let own = view
            .players
            .iter_mut()
            .find(|player| player.slot == SlotId::of::<0>());
        own.expect("own seat").gold = Some(99_999);
        let shelf = view
            .stock
            .iter_mut()
            .find(|stock| stock.team == Team::Radiant && stock.item == grenade);
        shelf.expect("a grenade shelf").left = 0;
    });
    purchase_result(
        &sessions[0],
        "item_bloodslinger",
        "PURCHASE_ITEM_OUT_OF_STOCK",
    );
}

/// The Hero Demo sells everything for nothing, so no price is out of reach.
#[test]
fn a_free_purchase_map_charges_no_gold() {
    let (_, sessions) = support::local_hero_demo_with_cheats(&[Team::Radiant, Team::Dire]);
    let gold = sessions[0]
        .own_player()
        .and_then(|player| player.gold)
        .expect("gold");
    let expensive = dotaoss_core::Catalogue::FULL
        .sold_items()
        .filter_map(dotaoss_core::item_def)
        .find(|item| item.cost > gold && item.stock.is_none())
        .expect("an item past the gold");
    purchase_result(&sessions[0], expensive.key, "PURCHASE_ITEM_SUCCESS");
}
