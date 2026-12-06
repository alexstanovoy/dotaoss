//! Fixed-seed admission checks through the real lockstep order path.

use super::local::mid_config;
use crate::game::{ActionPhase, ActionState, Entity, Modifier, OrderDelay};
use crate::local::LocalMatch;
use bota_client_core::order_legality::{
    OrderContext, UnknownReason, Verdict, item_readiness, mana_affordability,
};
use bota_core::{Catalogue, Control, ModifierKind, map_of};
use bota_proto::{
    AbilitySlot, Cheat, EffectId, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order, OutgoingOrder,
    RejectReason, ServerMsg, SlotId, TalentSlot, Target, Vec2, WorldView,
};

const SEED: u64 = 0x194b_70d3_18ff_2105;

fn send(local: &mut LocalMatch, order: Order, seq: u32) -> Vec<ServerMsg> {
    let given = OutgoingOrder {
        seq,
        unit: None,
        order,
        queue: false,
        seen: local.tick(),
    };
    local.step(&[&[given], &[]]).expect("step").remove(0)
}

fn base(hero: HeroId) -> (LocalMatch, Entity) {
    base_on(hero, mid_config().map, bota_proto::RulePreset::SoloMid)
}

fn base_on(
    hero: HeroId,
    map: bota_proto::MapId,
    preset: bota_proto::RulePreset,
) -> (LocalMatch, Entity) {
    let mut config = mid_config();
    config.map = map;
    config.rules = bota_core::rules_for(map, preset);
    config.cheats = true;
    config.picks[0].hero = hero;
    let (mut local, _) = LocalMatch::new(&config, &[OrderDelay::NONE]).expect("match");
    for (index, cheat) in [
        Cheat::Levels { count: 24 },
        Cheat::AllVision { on: true },
        Cheat::Item {
            item: ItemId::MANGO,
        },
        Cheat::Item {
            item: ItemId::TANGO,
        },
        Cheat::Item {
            item: ItemId::MAGIC_STICK,
        },
        Cheat::Item {
            item: ItemId::BOTTLE,
        },
        Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        },
        Cheat::Refresh,
    ]
    .into_iter()
    .enumerate()
    {
        let stream = send(&mut local, Order::Cheat { cheat }, index as u32 + 1);
        assert!(!is_rejected(&stream), "cheat {cheat:?}");
    }
    for slot in 0..6 {
        send(
            &mut local,
            Order::Learn {
                slot: AbilitySlot(slot),
            },
            20 + u32::from(slot),
        );
    }
    let hero = local.hero_of(0).expect("hero");
    (local, hero)
}

fn ctx<'a>(
    local: &LocalMatch,
    view: &'a WorldView,
    player: &'a bota_proto::PlayerView,
    cheats: bool,
) -> OrderContext<'a> {
    OrderContext::new(
        view,
        player,
        local.world().map,
        local.world().rules,
        Catalogue::FULL,
        cheats,
    )
}

fn is_rejected(stream: &[ServerMsg]) -> bool {
    stream
        .iter()
        .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. }))
}

fn snapshot(local: &mut LocalMatch) -> WorldView {
    local
        .restate()
        .remove(0)
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::Snapshot { view } => Some(view),
            _ => None,
        })
        .expect("snapshot")
}

fn compare(local: LocalMatch, order: Order, queue: bool) -> Verdict {
    compare_for(local, None, order, queue)
}

fn compare_for(
    mut local: LocalMatch,
    unit: Option<EntityId>,
    order: Order,
    queue: bool,
) -> Verdict {
    let view = snapshot(&mut local);
    let player = view
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .expect("player");
    let verdict = ctx(&local, &view, player, true).check(unit, order, queue);
    let given = OutgoingOrder {
        seq: 1000,
        unit,
        order,
        queue,
        seen: local.tick(),
    };
    let stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    let refusal = stream.iter().find_map(|msg| match msg {
        ServerMsg::OrderRejected { seq: 1000, reason } => Some(*reason),
        _ => None,
    });
    match verdict {
        Verdict::Legal => assert!(refusal.is_none(), "seed={SEED:x} {order:?}: {refusal:?}"),
        Verdict::Illegal(_) => assert!(
            refusal.is_some(),
            "seed={SEED:x} {order:?} was accepted: {verdict:?}"
        ),
        Verdict::Unknown(_) => (),
    }
    verdict
}

fn arrange(local: &mut LocalMatch, hero: Entity, state: usize) {
    // Cheats above provide the legal kit and levels. The wire has no cheat for exact
    // pools, charges or controls; fixture-only mutations isolate those boundaries.
    match state {
        1 => local.world_mut().put_modifier(
            hero,
            Modifier::new(ModifierKind::Stunned, None, None, Some(1000)),
        ),
        2 => local.world_mut().put_modifier(
            hero,
            Modifier::new(
                ModifierKind::Control {
                    control: Control::Silence,
                    effect: EffectId(92),
                },
                None,
                None,
                Some(1000),
            ),
        ),
        3 => local.world_mut().put_modifier(
            hero,
            Modifier::new(ModifierKind::HookFollowthrough, None, None, Some(1000)),
        ),
        4 => {
            local
                .world_mut()
                .abilities
                .get_mut(hero)
                .expect("book")
                .slots[0]
                .cooldown = 100
        }
        5 => local.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::ZERO,
        6 => {
            let world = local.world_mut();
            let ability = world.abilities.get(hero).expect("book").slots[0];
            let cost = world.ability_mana_cost(hero, ability.id, ability.level);
            world.mana.get_mut(hero).expect("mana").mana = Fixed::from_int(cost);
        }
        7 | 8 => {
            let stack = local
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("bag")
                .slots[2]
                .as_mut()
                .expect("stick");
            stack.charges = (state - 7) as u8;
        }
        9 => {
            let bag = local.world_mut().inventory.get_mut(hero).expect("bag");
            bag.slots.swap(0, 6);
        }
        10 => {
            local.world_mut().kill_by_hp_removal(hero, hero);
        }
        11 | 12 => {
            local
                .world_mut()
                .action
                .get_mut(hero)
                .expect("action")
                .state = ActionState::CastAbility {
                slot: AbilitySlot(0),
                target: Target::None,
                phase: if state == 11 {
                    ActionPhase::During { progress: 1 }
                } else {
                    ActionPhase::Before { progress: 1 }
                },
            };
        }
        13 => local.world_mut().put_modifier(
            hero,
            Modifier::new(ModifierKind::Feared, None, None, Some(1000)),
        ),
        _ => (),
    }
}

fn arrange_catalogue_item(local: &mut LocalMatch, hero: Entity, row: usize, random: u64) {
    let def = &bota_core::ITEMS[row % bota_core::ITEMS.len()];
    if def.retired {
        return;
    }
    let Some(mut stack) =
        crate::game::ItemStack::bought(def.id, SlotId((random & 1) as u8), local.tick())
            .or_else(|| crate::game::ItemStack::dropped(def.id))
    else {
        return;
    };
    let at = if def.limits.backpack {
        (random >> 8) as usize % 9
    } else {
        0
    };
    if def.charges > 0 || def.cast_charges > 0 {
        stack.charges = ((random >> 16) & 1) as u8;
        stack.free_charges = stack.charges.min(((random >> 17) & 1) as u8);
    }
    if def.cooldown > 0 {
        stack.cooldown = ((random >> 18) & 1) as u32;
    }
    stack.disassemble_until = local.tick() + 500;
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[at] = Some(stack);
}

#[test]
fn order_legality_fixed_seed_matches_local_match_in_disabled_and_resource_states() {
    let mut counts = [0; 3];
    let mut required = [0; 3]; // Legal Take, Put to an ally, Disassemble.
    let mut random = SEED;
    let mut catalogue_row = 0;
    for (hero_kind, preset) in [
        (HeroId::SHADOW_FIEND, bota_proto::RulePreset::Default),
        (HeroId::PUDGE, bota_proto::RulePreset::Default),
        (HeroId::SHADOW_FIEND, bota_proto::RulePreset::SoloMid),
        (HeroId::PUDGE, bota_proto::RulePreset::SoloMid),
    ] {
        let (base, hero) = base_on(hero_kind, bota_core::DOTA_ID, preset);
        for state in 0..14 {
            let mut local = base.clone();
            let at = local.world().map.fountains[0];
            let branch =
                crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), local.tick())
                    .expect("branch");
            local.world_mut().lay_loot(branch, at);
            let build = bota_core::ITEMS
                .iter()
                .find(|def| {
                    !def.retired
                        && !def.components.is_empty()
                        && def.disassemble != bota_core::DisassembleRule::Never
                })
                .expect("disassemblable row");
            let mut stack =
                crate::game::ItemStack::bought(build.id, SlotId(0), local.tick()).expect("build");
            stack.disassemble_until = local.tick() + 500;
            local
                .world_mut()
                .inventory
                .get_mut(hero)
                .expect("bag")
                .slots[5] = Some(stack);
            send(
                &mut local,
                Order::Cheat {
                    cheat: Cheat::AllVision { on: state % 2 == 0 },
                },
                16000,
            );
            if state != 3 || hero_kind == HeroId::PUDGE {
                arrange(&mut local, hero, state);
            }
            let view = snapshot(&mut local);
            let id = view.players[0].unit.expect("identity survives death");
            let mut targets = vec![
                Target::None,
                Target::Pos(Vec2::from_ints(9000, 9000)),
                Target::Unit(id),
                Target::Unit(EntityId {
                    idx: u32::MAX,
                    generation: u32::MAX,
                }),
            ];
            targets.extend(view.units.iter().map(|unit| Target::Unit(unit.id)));
            targets.extend(view.loot.iter().map(|loot| Target::Unit(loot.id)));
            targets.extend(view.runes.iter().map(|rune| Target::Unit(rune.id)));
            let courier = local.world().seats[0]
                .courier
                .and_then(|unit| local.handle_of(0, unit));
            let loot = view.loot.first().expect("nearby loot").id;
            for _ in 0..100 {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                let slot = ((random >> 16) % 18) as u8;
                let target = targets[((random >> 32) as usize) % targets.len()];
                let order = match random % 22 {
                    0 => Order::Move { target },
                    1 => Order::Attack { target },
                    2 => Order::MoveDirection {
                        toward: Vec2::from_ints(9000, 9000),
                    },
                    3 => Order::Cast {
                        slot: AbilitySlot(slot),
                        target,
                    },
                    4 | 5 => Order::Use {
                        slot: ItemSlot(slot),
                        target,
                    },
                    6 => Order::Put {
                        slot: ItemSlot(slot),
                        target,
                    },
                    7 => Order::Take { target },
                    8 => Order::Buy {
                        item: ItemId(((random >> 40) % (bota_core::ITEMS.len() as u64 + 1)) as u16),
                    },
                    9 => Order::Sell {
                        slot: ItemSlot(slot),
                    },
                    10 => Order::Swap {
                        from: ItemSlot(slot),
                        to: ItemSlot(((random >> 24) % 18) as u8),
                    },
                    11 => Order::Learn {
                        slot: AbilitySlot(slot),
                    },
                    12 => Order::LearnTalent {
                        talent: TalentSlot(slot),
                    },
                    13 => Order::LearnAttributeBonus,
                    14 => Order::Glyph,
                    15 => Order::SwitchWard {
                        slot: ItemSlot(slot),
                    },
                    16 => Order::Disassemble {
                        slot: ItemSlot(slot),
                    },
                    17 => Order::SetCombineLock {
                        slot: ItemSlot(slot),
                        locked: true,
                    },
                    19 => Order::Take {
                        target: Target::Unit(loot),
                    },
                    20 => Order::Put {
                        slot: ItemSlot(0),
                        target: Target::Unit(courier.expect("courier")),
                    },
                    21 => Order::Disassemble { slot: ItemSlot(5) },
                    _ => Order::Cheat {
                        cheat: Cheat::Gold { amount: 1 },
                    },
                };
                let mut candidate = local.clone();
                arrange_catalogue_item(&mut candidate, hero, catalogue_row, random);
                catalogue_row += 1;
                let verdict = compare(candidate, order, random & 64 != 0);
                if verdict == Verdict::Legal {
                    match order {
                        Order::Take { .. } => required[0] += 1,
                        Order::Put {
                            target: Target::Unit(_),
                            ..
                        } => required[1] += 1,
                        Order::Disassemble { .. } => required[2] += 1,
                        _ => (),
                    }
                }
                counts[match verdict {
                    Verdict::Legal => 0,
                    Verdict::Illegal(_) => 1,
                    Verdict::Unknown(_) => 2,
                }] += 1;
            }
        }
    }
    assert!(
        required.iter().all(|&count| count > 0),
        "legal operation coverage {required:?}"
    );
    eprintln!("legal Take / Put-to-ally / Disassemble: {required:?}");
    assert!(counts[0] > 100, "legal coverage {counts:?}");
    assert!(counts[1] > 100, "illegal coverage {counts:?}");
    assert!(counts[2] > 20, "uncertain coverage {counts:?}");
    eprintln!(
        "seed={SEED:x}: legal={} illegal={} unknown={}",
        counts[0], counts[1], counts[2]
    );
}

#[test]
fn dagon_ii_is_usable_by_its_owner_and_restricted_for_an_enemy_carrier() {
    for (owner, server, client) in [
        (SlotId(0), Ok(()), Verdict::Legal),
        (
            SlotId(1),
            Err(RejectReason::ItemRestricted),
            Verdict::Illegal(RejectReason::ItemRestricted),
        ),
    ] {
        let (mut local, hero) = base(HeroId::PUDGE);
        let enemy = local.hero_of(1).expect("enemy hero");
        let target = local.handle_of(0, enemy).expect("visible enemy");
        let dagon = bota_core::item_by_key("item_dagon_2").expect("Dagon II");
        let stack =
            crate::game::ItemStack::bought(dagon, owner, local.tick()).expect("Dagon II stack");
        local
            .world_mut()
            .inventory
            .get_mut(hero)
            .expect("bag")
            .slots[5] = Some(stack);

        assert_eq!(
            local.world().validate_order(
                SlotId(0),
                None,
                &Order::Use {
                    slot: ItemSlot(5),
                    target: Target::Unit(crate::game::wire_id(enemy)),
                },
            ),
            server
        );
        let order = Order::Use {
            slot: ItemSlot(5),
            target: Target::Unit(target),
        };
        assert_eq!(compare(local, order, false), client);
    }
}

#[test]
fn order_legality_reports_rounded_mana_as_unknown() {
    assert_eq!(
        mana_affordability(1, 1),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
}

fn pudge_with_items() -> (LocalMatch, Entity, [Order; 4]) {
    let (mut local, hero) = base(HeroId::PUDGE);
    let world = local.world_mut();
    let bkb = bota_core::item_by_key("item_black_king_bar").expect("Black King Bar");
    let tick = world.tick;
    let bag = world.inventory.get_mut(hero).expect("Pudge's inventory");
    bag.slots[0] = crate::game::ItemStack::bought(bkb, SlotId(0), tick);
    bag.slots[1] = crate::game::ItemStack::bought(ItemId::BLINK_DAGGER, SlotId(0), tick);
    let home = world.pos(hero).expect("Pudge's position");
    let fountain = bota_core::fountain_landing_aim(world.map, bota_proto::Team::Radiant);
    let orders = [
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(home),
        },
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
        Order::Use {
            slot: ItemSlot(1),
            target: Target::Pos(home),
        },
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(fountain),
        },
    ];
    (local, hero, orders)
}

fn assert_pudge_admission(local: &mut LocalMatch, orders: [Order; 4], held: bool) {
    let view = snapshot(local);
    let pudge = view
        .units
        .iter()
        .find(|unit| Some(unit.id) == view.players[0].unit)
        .expect("Pudge in own view");
    let scroll = pudge.town_portal.as_ref().expect("TP scroll");
    let ready = if held {
        Verdict::Illegal(RejectReason::Disabled)
    } else {
        Verdict::Legal
    };
    assert_eq!(item_readiness(pudge, ItemSlot::TOWN_PORTAL, scroll), ready);
    for order in orders {
        let expected = if !held
            && matches!(
                order,
                Order::Use {
                    slot: ItemSlot::TOWN_PORTAL,
                    ..
                }
            ) {
            Verdict::Unknown(UnknownReason::DynamicGround)
        } else {
            ready
        };
        let stream = send(&mut local.clone(), order, 1000);
        let refusal = stream.iter().find_map(|msg| match msg {
            ServerMsg::OrderRejected { seq: 1000, reason } => Some(*reason),
            _ => None,
        });
        assert_eq!(refusal, held.then_some(RejectReason::Disabled), "{order:?}");
        assert_eq!(
            ctx(local, &view, &view.players[0], true).check(None, order, false),
            expected,
            "{order:?}"
        );
    }
}

#[test]
fn order_legality_idle_pudge_can_cast_meat_hook_and_use_items() {
    let (mut local, _, orders) = pudge_with_items();
    assert_pudge_admission(&mut local, orders, false);
}

#[test]
fn order_legality_pudge_followthrough_blocks_ready_casts_and_items_until_it_ends() {
    let (mut local, hero, orders) = pudge_with_items();
    assert!(!is_rejected(&send(&mut local, orders[0], 1000)));
    for _ in 0..bota_core::rules::TICKS_PER_SECOND {
        if local.world().muted(hero) {
            break;
        }
        local.step(&[&[], &[]]).expect("advance the cast");
    }
    assert!(local.world().muted(hero), "the hook applies followthrough");
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cheat {
            cheat: Cheat::Refresh
        },
        1001
    )));
    assert!(
        local.world().muted(hero),
        "refresh leaves followthrough active"
    );
    assert_pudge_admission(&mut local, orders, true);

    for _ in 0..bota_core::rules::HOOK_FOLLOWTHROUGH_TICKS {
        local.step(&[&[], &[]]).expect("advance followthrough");
    }
    assert!(!local.world().muted(hero));
    assert_pudge_admission(&mut local, orders, false);
}

#[test]
fn order_legality_exercises_valid_casts_and_items_in_each_arranged_state() {
    for (map, preset) in [
        (bota_core::DEMO_ID, bota_proto::RulePreset::Default),
        (bota_core::DOTA_ID, bota_proto::RulePreset::SoloMid),
    ] {
        for state in 0..14 {
            let caster = if state == 3 {
                HeroId::PUDGE
            } else {
                HeroId::SHADOW_FIEND
            };
            let (mut local, hero) = base_on(caster, map, preset);
            arrange(&mut local, hero, state);
            for order in [
                Order::Move {
                    target: Target::Pos(Vec2::from_ints(8000, 8000)),
                },
                Order::Attack {
                    target: Target::None,
                },
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: if caster == HeroId::PUDGE {
                        Target::Pos(Vec2::from_ints(8000, 8000))
                    } else {
                        Target::None
                    },
                },
                Order::Use {
                    slot: ItemSlot(0),
                    target: Target::None,
                },
                Order::Use {
                    slot: ItemSlot(1),
                    target: Target::Pos(Vec2::from_ints(8000, 8000)),
                },
                Order::Use {
                    slot: ItemSlot(2),
                    target: Target::None,
                },
                Order::Use {
                    slot: ItemSlot(6),
                    target: Target::None,
                },
            ] {
                let verdict = compare(local.clone(), order, false);
                if matches!(order, Order::Move { .. } | Order::Attack { .. }) {
                    assert_eq!(
                        verdict.is_illegal(),
                        state == 10,
                        "body admission in state {state}"
                    );
                }
                if matches!(order, Order::Cast { .. }) && caster == HeroId::SHADOW_FIEND {
                    match state {
                        1 | 4 | 5 | 10 | 13 => {
                            assert!(verdict.is_illegal(), "blocked cast in state {state}")
                        }
                        12 => assert_eq!(verdict, Verdict::Unknown(UnknownReason::QueueState)),
                        _ => assert_eq!(verdict, Verdict::Legal, "ready cast in state {state}"),
                    }
                }
            }
        }
    }
}

#[test]
fn order_legality_leaves_a_gem_sale_to_the_server_which_takes_it_only_while_fresh() {
    let (mut fresh, hero) = base(HeroId::SHADOW_FIEND);
    let tick = fresh.world_mut().tick;
    fresh
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[0] = Some(crate::game::ItemStack {
        bought_tick: tick,
        touched: false,
        ..super::support::a_stack_of(ItemId::GEM_OF_TRUE_SIGHT, 0)
    });
    let mut stale = fresh.clone();
    stale
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[0]
        .as_mut()
        .expect("gem")
        .touched = true;
    let sale = Order::Sell { slot: ItemSlot(0) };
    let unknown = Verdict::Unknown(UnknownReason::PurchaseHistory);
    assert_eq!(compare(fresh.clone(), sale, false), unknown);
    assert_eq!(compare(stale.clone(), sale, false), unknown);
    assert!(!is_rejected(&send(&mut fresh, sale, 5000)));
    let refused = send(&mut stale, sale, 5000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::Unsellable,
            ..
        }
    )));
}

#[test]
fn order_legality_distinguishes_free_and_bought_scroll_sales_only_at_the_server() {
    let (mut free, hero) = base(HeroId::SHADOW_FIEND);
    let mut bought = free.clone();
    let free_tp = free
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .town_portal
        .as_mut()
        .expect("slot")
        .as_mut()
        .expect("scroll");
    free_tp.free_charges = free_tp.charges;
    bought
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .town_portal
        .as_mut()
        .expect("slot")
        .as_mut()
        .expect("scroll")
        .free_charges = 0;
    let scroll = |view: WorldView| {
        view.units
            .into_iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero")
            .town_portal
    };
    let free_view = scroll(snapshot(&mut free)).expect("free scroll");
    let mut bought_view = scroll(snapshot(&mut bought)).expect("bought scroll");
    assert_eq!(
        free_view.sell_price, None,
        "a free scroll has no sell price"
    );
    assert_eq!(
        bought_view.sell_price,
        Some(200),
        "a bought two-charge scroll carries its refund price"
    );
    bought_view.sell_price = None;
    assert_eq!(
        free_view, bought_view,
        "charge provenance is absent from the item view beyond sell_price"
    );
    let unknown = Verdict::Unknown(UnknownReason::PurchaseHistory);
    let sale = Order::Sell {
        slot: ItemSlot::TOWN_PORTAL,
    };
    assert_eq!(compare(free.clone(), sale, false), unknown);
    assert_eq!(compare(bought.clone(), sale, false), unknown);
    let refused = send(&mut free, sale, 5000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::Unsellable,
            ..
        }
    )));
    let accepted = send(&mut bought, sale, 5000);
    assert!(!is_rejected(&accepted));
}

#[test]
fn order_legality_uses_the_issued_ledger_for_a_full_cast_point_queue() {
    use bota_client_core::order_legality::pseudo_queue::PseudoQueue;
    use bota_client_core::{ControlledUnit, IssuedOrder};
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let mut ledger = PseudoQueue::default();
    for index in 0..=bota_core::rules::MAX_QUEUED_ORDERS {
        let view = snapshot(&mut local);
        let player = &view.players[0];
        let body = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == player.unit)
            .expect("hero");
        let order = Order::Cast {
            slot: AbilitySlot(if index == 0 { 5 } else { 0 }),
            target: Target::None,
        };
        ledger.give(
            200 + index as u32,
            IssuedOrder::hero(order),
            view.tick,
            body,
        );
        let stream = send(&mut local, order, 200 + index as u32);
        assert!(!is_rejected(&stream), "queue entry {index}");
        let now = snapshot(&mut local);
        let body = now
            .units
            .iter()
            .find(|unit| Some(unit.id) == now.players[0].unit)
            .expect("hero");
        ledger.observe(Some(body), None);
    }
    let view = snapshot(&mut local);
    let context = ctx(&local, &view, &view.players[0], true);
    let cast = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    assert_eq!(
        context.check(None, cast, false),
        Verdict::Unknown(UnknownReason::QueueState)
    );
    assert_eq!(
        context.check_with_ledger(None, cast, false, ledger.owed(ControlledUnit::Hero)),
        Verdict::Illegal(bota_proto::RejectReason::QueueFull)
    );
    let stream = send(&mut local, cast, 1000);
    assert!(stream.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            seq: 1000,
            reason: bota_proto::RejectReason::QueueFull
        }
    )));
}

#[test]
fn order_legality_handles_oversized_and_extreme_public_views_without_panicking() {
    use bota_client_core::order_legality::{Reservations, ability_readiness, item_readiness};
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let mut view = snapshot(&mut local);
    let hero = view.players[0].unit.expect("hero");
    let unit = view
        .units
        .iter_mut()
        .find(|unit| unit.id == hero)
        .expect("unit");
    unit.mana = i32::MIN;
    unit.abilities[0].mana_cost = Some(i32::MAX);
    assert!(ability_readiness(unit, &unit.abilities[0]).is_illegal());
    unit.items[0].as_mut().expect("item").mana_cost = i32::MIN;
    assert!(!item_readiness(unit, ItemSlot(0), unit.items[0].as_ref().expect("item")).is_legal());
    let reservations = Reservations::of(unit, &Default::default());
    assert!(!reservations.allows_cast(unit.mana, unit.abilities[0].id, i32::MAX, false));
    assert!(!reservations.names(usize::MAX));
    unit.pos.x = Fixed::MIN;
    let context = ctx(&local, &view, &view.players[0], true);
    assert_eq!(
        context.check(
            None,
            Order::Move {
                target: Target::None
            },
            false
        ),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
    let template = view.units[0].clone();
    view.units
        .resize(bota_proto::limits::MAX_VIEW_UNITS + 1, template);
    assert_eq!(
        ctx(&local, &view, &view.players[0], true).check(None, Order::Glyph, false),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
}

#[test]
fn order_legality_keeps_fractional_and_exact_one_mana_admission_distinct_from_the_view() {
    let (mut fraction, hero) = base(HeroId::SHADOW_FIEND);
    fraction
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[5] = crate::game::ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SlotId(0), 0);
    fraction.world_mut().seats[0].item_clocks.clear();
    fraction
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .mana_cost_rate_bp = 200;
    fraction.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::from_ratio(1, 2);
    let mut exact = fraction.clone();
    exact.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::ONE;
    for local in [&mut fraction, &mut exact] {
        let view = snapshot(local);
        let unit = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero");
        assert_eq!(unit.mana, 1);
        assert_eq!(unit.items[5].as_ref().expect("scroll").mana_cost, 1);
    }
    let view = snapshot(&mut exact);
    let fountain = view
        .units
        .iter()
        .find(|unit| {
            unit.kind == bota_proto::UnitKind::Fountain && unit.team == view.players[0].team
        })
        .expect("fountain")
        .id;
    let order = Order::Use {
        slot: ItemSlot(5),
        target: Target::Unit(fountain),
    };
    assert_eq!(
        compare(fraction.clone(), order, false),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    assert_eq!(
        compare(exact.clone(), order, false),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    let refused = send(&mut fraction, order, 6000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::NotEnoughMana,
            ..
        }
    )));
    let accepted = send(&mut exact, order, 6000);
    assert!(!is_rejected(&accepted));
}

#[test]
fn order_legality_does_not_infer_an_empty_mana_capacity_from_a_rounded_zero_maximum() {
    let (mut has_pool, hero) = base(HeroId::SHADOW_FIEND);
    has_pool
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .max_mana = Fixed::from_ratio(1, 2);
    has_pool.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::ZERO;
    let mut empty = has_pool.clone();
    empty
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .max_mana = Fixed::ZERO;
    for local in [&mut has_pool, &mut empty] {
        let view = snapshot(local);
        let unit = view
            .units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero");
        assert_eq!((unit.mana, unit.max_mana), (0, 0));
    }
    let order = Order::Use {
        slot: ItemSlot(0),
        target: Target::None,
    };
    let unknown = Verdict::Unknown(UnknownReason::RoundedMana);
    assert_eq!(compare(has_pool.clone(), order, false), unknown);
    assert_eq!(compare(empty.clone(), order, false), unknown);
    let accepted = send(&mut has_pool, order, 7000);
    assert!(!is_rejected(&accepted));
    let refused = send(&mut empty, order, 7000);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::NotReady,
            ..
        }
    )));
}

#[test]
fn order_legality_does_not_equate_a_shown_target_with_cached_hostility_sight() {
    let (mut stale, caster) = base(HeroId::SHADOW_FIEND);
    let off = OutgoingOrder {
        seq: 8000,
        unit: None,
        seen: stale.tick(),
        queue: false,
        order: Order::Cheat {
            cheat: Cheat::AllVision { on: false },
        },
    };
    let stop = OutgoingOrder {
        seq: 8000,
        unit: None,
        seen: stale.tick(),
        queue: false,
        order: Order::Move {
            target: Target::None,
        },
    };
    stale
        .step(&[&[off], &[stop]])
        .expect("normal vision and both spawn protections ended");
    let enemy = stale.hero_of(1).expect("enemy");
    let at = stale
        .world()
        .transform
        .get(caster)
        .expect("caster position")
        .pos;
    stale
        .world_mut()
        .transform
        .get_mut(enemy)
        .expect("enemy position")
        .pos = at + Vec2::from_ints(100, 0);
    // Exercise a unit-target spell without a hidden self-control capability. The server
    // validates the held slot, not the hero's catalogue kit.
    let ability = &mut stale
        .world_mut()
        .abilities
        .get_mut(caster)
        .expect("book")
        .slots[0];
    ability.id = bota_proto::AbilityId::DISMEMBER;
    ability.level = 1;
    let mut fresh = stale.clone();
    fresh.world_mut().settle();
    let mut stale_view = snapshot(&mut stale);
    let mut fresh_view = snapshot(&mut fresh);
    // No unit holds a target or swings here: what the aggro entries tell is the stance of a hero,
    // which reads the sight its own side holds of the enemy, the cache this test leaves stale.
    for view in [&mut stale_view, &mut fresh_view] {
        assert!(
            view.aggro
                .iter()
                .all(|entry| entry.target.is_none() && entry.swing.is_none()),
            "only a stance is told"
        );
        view.aggro.clear();
    }
    let target = stale_view
        .units
        .iter()
        .find(|unit| Some(unit.id) == stale_view.players[1].unit)
        .expect("shown enemy")
        .id;
    assert_eq!(
        stale_view, fresh_view,
        "the cached hostility visibility is absent from the snapshot"
    );
    let order = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Unit(target),
    };
    let before = compare(stale.clone(), order, false);
    let after = compare(fresh.clone(), order, false);
    assert!(matches!(before, Verdict::Unknown(_)));
    assert_eq!(before, after);
    let refused = send(&mut stale, order, 8001);
    assert!(refused.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            reason: bota_proto::RejectReason::WrongTargetKind,
            ..
        }
    )));
    let accepted = send(&mut fresh, order, 8001);
    assert!(!is_rejected(&accepted));
}

#[test]
fn order_legality_accepts_a_scroll_swap_into_an_empty_dedicated_hero_slot() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .town_portal
        .as_mut()
        .expect("dedicated slot")
        .take();
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[5] = crate::game::ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SlotId(0), 0);
    assert_eq!(
        compare(
            local,
            Order::Swap {
                from: ItemSlot(5),
                to: ItemSlot::TOWN_PORTAL
            },
            false
        ),
        Verdict::Legal
    );
}

#[test]
fn order_legality_rejects_a_scroll_swap_when_a_courier_has_no_dedicated_slot() {
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let courier = local.world().seats[0].courier.expect("courier");
    local
        .world_mut()
        .inventory
        .get_mut(courier)
        .expect("bag")
        .slots[0] = crate::game::ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SlotId(0), 0);
    let id = local.handle_of(0, courier).expect("courier handle");
    let view = snapshot(&mut local);
    let context = ctx(&local, &view, &view.players[0], true);
    let order = Order::Swap {
        from: ItemSlot(0),
        to: ItemSlot::TOWN_PORTAL,
    };
    assert_eq!(
        context.check(Some(id), order, false),
        Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind)
    );
    let given = OutgoingOrder {
        seq: 9000,
        unit: Some(id),
        seen: local.tick(),
        order,
        queue: false,
    };
    let stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    assert!(stream.iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            seq: 9000,
            reason: bota_proto::RejectReason::WrongTargetKind
        }
    )));
}

#[test]
fn order_legality_rejects_provably_invalid_scroll_targets_before_ground_uncertainty() {
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let view = snapshot(&mut local);
    let own = view.players[0].unit.expect("own hero");
    let enemy = view.players[1].unit.expect("enemy hero");
    for target in [Target::None, Target::Unit(own), Target::Unit(enemy)] {
        let order = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target,
        };
        let mut probe = local.clone();
        let refused = send(&mut probe, order, 10000);
        assert!(refused.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                reason: bota_proto::RejectReason::WrongTargetKind,
                ..
            }
        )));
        assert_eq!(
            compare(local.clone(), order, false),
            Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind)
        );
    }
}

#[test]
fn order_legality_does_not_apply_the_hero_talent_view_to_a_named_courier() {
    let (mut local, _) = base(HeroId::SHADOW_FIEND);
    let view = snapshot(&mut local);
    let talents = view
        .talents
        .iter()
        .find(|talents| talents.slot == SlotId(0))
        .expect("hero talents");
    assert!(talents.may_learn.expect("own facts").has(TalentSlot(0)));
    assert_eq!(talents.may_learn_attribute_bonus, Some(true));
    let courier = local.world().seats[0].courier.expect("courier");
    let id = local.handle_of(0, courier).expect("handle");
    for order in [
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_eq!(compare(local.clone(), order, false), Verdict::Legal);
        assert_eq!(
            compare_for(local.clone(), Some(id), order, false),
            Verdict::Unknown(UnknownReason::HiddenState)
        );
    }
}

#[test]
fn order_legality_uses_the_seat_death_for_courier_stash_disassembly() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let courier = local.world().seats[0].courier.expect("courier");
    let id = local.handle_of(0, courier).expect("handle");
    let teleport = OutgoingOrder {
        seq: 100,
        unit: Some(id),
        seen: local.tick(),
        queue: false,
        order: Order::Cheat {
            cheat: Cheat::Teleport {
                at: Vec2::from_ints(9000, 9000),
            },
        },
    };
    let stream = local.step(&[&[teleport], &[]]).expect("teleport").remove(0);
    assert!(!is_rejected(&stream));
    assert!(!local.world().at_shop(courier));
    let item = bota_core::ITEMS
        .iter()
        .find(|def| {
            !def.retired
                && !def.unbuyable
                && !def.components.is_empty()
                && def.disassemble != bota_core::DisassembleRule::Never
        })
        .expect("disassemblable item")
        .id;
    let mut stack = crate::game::ItemStack::bought(item, SlotId(0), local.tick()).expect("item");
    stack.disassemble_until = local.tick() + bota_core::rules::DISASSEMBLY_WINDOW_TICKS;
    local.world_mut().seats[0].stash.slots[0] = Some(stack);
    let order = Order::Disassemble {
        slot: ItemSlot(
            (bota_core::rules::INVENTORY_SLOTS + bota_core::rules::BACKPACK_SLOTS) as u8,
        ),
    };
    assert_eq!(
        compare_for(local.clone(), Some(id), order, false),
        Verdict::Illegal(bota_proto::RejectReason::NotAtShop)
    );
    local.world_mut().kill_by_hp_removal(hero, hero);
    local.world_mut().seats[0].stash.slots[0]
        .as_mut()
        .expect("item")
        .disassemble_until = local.tick() + bota_core::rules::DISASSEMBLY_WINDOW_TICKS;
    let view = snapshot(&mut local);
    assert!(view.players[0].respawn_left > 0);
    assert!(
        view.players[0].stash.as_ref().expect("stash")[0]
            .as_ref()
            .expect("item")
            .disassembly
            .is_some()
    );
    assert_eq!(
        compare_for(local.clone(), Some(id), order, false),
        Verdict::Legal
    );
    let given = OutgoingOrder {
        seq: 1001,
        unit: Some(id),
        order,
        queue: false,
        seen: local.tick(),
    };
    let stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    assert!(!is_rejected(&stream));
    assert!(
        local.world().seats[0]
            .stash
            .slots
            .iter()
            .flatten()
            .all(|stack| stack.id != item)
    );
}

#[test]
fn order_legality_rejects_known_bad_cheats_even_when_created_seat_status_is_hidden() {
    let (local, _) = base(HeroId::SHADOW_FIEND);
    let mut spec = bota_proto::ModifierSpec::NOMINAL;
    spec.mana_cost_rate = bota_proto::ModifierSpec::MAX_SCALE + 1;
    for cheat in [
        Cheat::ApplyModifier {
            target: Target::None,
            spec,
            ticks: 1,
        },
        Cheat::ApplyModifier {
            target: Target::None,
            spec: bota_proto::ModifierSpec::NOMINAL,
            ticks: 0,
        },
        Cheat::Item {
            item: ItemId(u16::MAX),
        },
    ] {
        let order = Order::Cheat { cheat };
        let mut probe = local.clone();
        let stream = send(&mut probe, order, 12000);
        assert!(stream.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                reason: bota_proto::RejectReason::BadCheat,
                ..
            }
        )));
        assert_eq!(
            compare(local.clone(), order, false),
            Verdict::Illegal(bota_proto::RejectReason::BadCheat)
        );
    }
}

fn put_after_cast_can_be_refused(mut local: LocalMatch, slot: ItemSlot) {
    let view = snapshot(&mut local);
    let context = ctx(&local, &view, &view.players[0], true);
    let order = Order::Put {
        slot,
        target: Target::None,
    };
    let verdict = context.check(None, order, false);
    assert!(
        local
            .world()
            .validate_order(SlotId(0), None, &order)
            .is_ok()
    );
    assert_eq!(
        context.check_with_ledger(
            None,
            order,
            false,
            &bota_client_core::order_legality::pseudo_queue::OwedOrders::default()
        ),
        Verdict::Unknown(UnknownReason::QueueState),
        "room in a ledger cannot prove take-up acceptance"
    );
    let mut stream = send(&mut local, order, 13000);
    let mut refused = false;
    for _ in 0..64 {
        refused = stream.iter().any(|message| {
            matches!(
                message,
                ServerMsg::OrderRejected {
                    seq: 13000,
                    reason: bota_proto::RejectReason::EmptySlot
                }
            )
        });
        if refused {
            break;
        }
        stream = local.step(&[&[], &[]]).expect("cast completes").remove(0);
    }
    assert!(
        refused,
        "the held item disappears before the queued put is taken up"
    );
    assert_eq!(verdict, Verdict::Unknown(UnknownReason::QueueState));
}

#[test]
fn order_legality_defers_a_put_behind_the_last_mango_use() {
    let (mut local, hero) = base_on(
        HeroId::PUDGE,
        bota_proto::MapId(0),
        bota_proto::RulePreset::Default,
    );
    let shop = local.world().map.secret_shops[0].pos;
    local.world_mut().transform.get_mut(hero).expect("hero").pos = shop;
    local.world_mut().mana.get_mut(hero).expect("mana").mana = Fixed::from_int(75);
    local
        .world_mut()
        .stats
        .get_mut(hero)
        .expect("stats")
        .max_mana = Fixed::from_int(900);
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[0]
        .as_mut()
        .expect("mango")
        .charges = 1;
    local
        .world_mut()
        .action
        .get_mut(hero)
        .expect("action")
        .state = ActionState::UseItem {
        slot: ItemSlot(0),
        target: Target::None,
        phase: ActionPhase::Before { progress: 0 },
    };
    put_after_cast_can_be_refused(local, ItemSlot(0));
}

#[test]
fn order_legality_defers_a_put_that_can_be_sold_during_the_cast_point() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let mut item = crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), local.tick())
        .expect("branch");
    item.for_sale = true;
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[7] = Some(item);
    local
        .world_mut()
        .action
        .get_mut(hero)
        .expect("action")
        .state = ActionState::CastAbility {
        slot: AbilitySlot(2),
        target: Target::None,
        phase: ActionPhase::Before { progress: 1 },
    };
    put_after_cast_can_be_refused(local, ItemSlot(7));
}

#[test]
fn order_legality_refuses_sale_of_another_seats_item() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[0] = crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(1), 0);
    assert_eq!(
        compare(local, Order::Sell { slot: ItemSlot(0) }, false),
        Verdict::Illegal(bota_proto::RejectReason::NotYourItem)
    );
}

#[test]
fn order_legality_shift_queue_accepts_the_last_place_but_refuses_overflow() {
    let (local, hero) = base(HeroId::SHADOW_FIEND);
    for (count, expected) in [
        (31, Verdict::Legal),
        (32, Verdict::Illegal(bota_proto::RejectReason::QueueFull)),
    ] {
        let mut probe = local.clone();
        let mut queue = crate::game::OrderQueue::default();
        for seq in 0..count {
            assert!(queue.push(crate::game::Queued {
                order: Order::Move {
                    target: Target::Pos(Vec2::from_ints(7000, 7000))
                },
                seq,
                giver: None,
                layout_epoch: 0,
            }));
        }
        probe.world_mut().queue.insert(hero, queue);
        assert_eq!(
            compare(
                probe,
                Order::Move {
                    target: Target::None
                },
                true
            ),
            expected
        );
    }
}

#[test]
fn order_legality_glyph_is_ready_at_zero_but_not_one_tick() {
    let (local, _) = base(HeroId::SHADOW_FIEND);
    for (left, expected) in [
        (0, Verdict::Legal),
        (1, Verdict::Illegal(bota_proto::RejectReason::OnCooldown)),
    ] {
        let mut probe = local.clone();
        // A charge held, and the seven seconds between uses `left` ticks from ending.
        let tick = probe.tick();
        let glyph = &mut probe.world_mut().glyphs[0];
        glyph.charges = 1;
        glyph.usable_at = tick + left;
        assert_eq!(compare(probe, Order::Glyph, false), expected);
    }
}

#[test]
fn order_legality_bad_slot_overrides_uncertain_portal_destination() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    // A portal's destination is uncertain, but its backpack slot is certainly unusable.
    local
        .world_mut()
        .inventory
        .get_mut(hero)
        .expect("bag")
        .slots[7] = crate::game::ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SlotId(0), 0);
    assert_eq!(
        compare(
            local,
            Order::Use {
                slot: ItemSlot(7),
                target: Target::None
            },
            false
        ),
        Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind)
    );
}

#[test]
fn order_legality_a_courier_cannot_take_a_rune_but_a_hero_can() {
    let (mut local, _) = base_on(
        HeroId::SHADOW_FIEND,
        bota_proto::MapId(0),
        bota_proto::RulePreset::Default,
    );
    let at = local.world().map.rune_spots[3].at;
    send(
        &mut local,
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(400, 0),
            },
        },
        14999,
    );
    send(
        &mut local,
        Order::Cheat {
            cheat: Cheat::SpawnRune {
                kind: bota_proto::RuneKind::Haste,
                at,
            },
        },
        15000,
    );
    let view = snapshot(&mut local);
    let rune = view.runes.first().expect("spawned rune").id;
    let courier = local.world().seats[0].courier.expect("courier");
    let id = local.handle_of(0, courier).expect("handle");
    let order = Order::Take {
        target: Target::Unit(rune),
    };
    assert_eq!(
        compare_for(local.clone(), Some(id), order, false),
        Verdict::Illegal(bota_proto::RejectReason::WrongTargetKind)
    );
    assert_eq!(compare(local, order, false), Verdict::Legal);
}

#[test]
fn order_legality_one_tick_cooldown_still_refuses_a_cast() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    local
        .world_mut()
        .abilities
        .get_mut(hero)
        .expect("book")
        .slots[0]
        .cooldown = 1;
    assert_eq!(
        compare(
            local,
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::None
            },
            false
        ),
        Verdict::Illegal(bota_proto::RejectReason::OnCooldown)
    );
}

#[test]
fn order_legality_all_body_orders_that_wait_for_a_cast_keep_take_up_uncertain() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let at = local.world().map.fountains[0];
    let branch = crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), local.tick())
        .expect("branch");
    local.world_mut().lay_loot(branch, at);
    let loot = snapshot(&mut local).loot[0].id;
    let courier = local.world().seats[0].courier.expect("courier");
    let courier = local.handle_of(0, courier).expect("courier handle");
    arrange(&mut local, hero, 12);
    for order in [
        Order::Put {
            slot: ItemSlot(0),
            target: Target::None,
        },
        Order::Put {
            slot: ItemSlot(0),
            target: Target::Pos(at),
        },
        Order::Take {
            target: Target::Unit(loot),
        },
        Order::Move {
            target: Target::Unit(courier),
        },
        Order::Attack {
            target: Target::Unit(courier),
        },
        Order::Move {
            target: Target::Pos(at),
        },
        Order::MoveDirection { toward: at },
    ] {
        assert_eq!(
            compare(local.clone(), order, false),
            Verdict::Unknown(UnknownReason::QueueState),
            "{order:?}"
        );
    }
    assert_eq!(
        compare(
            local,
            Order::Move {
                target: Target::None
            },
            false
        ),
        Verdict::Legal,
        "a halt interrupts instead of waiting"
    );
}

#[test]
fn order_legality_take_loot_behind_a_cast_is_unknown_when_another_carrier_can_take_it_first() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let at = local.world().map.fountains[0];
    let branch = crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), local.tick())
        .expect("branch");
    let physical_loot = local.world_mut().lay_loot(branch, at);
    let loot = snapshot(&mut local).loot[0].id;
    let courier = local.world().seats[0].courier.expect("courier");
    local
        .world_mut()
        .transform
        .get_mut(courier)
        .expect("courier position")
        .pos = at;
    let courier = local.handle_of(0, courier).expect("courier handle");
    arrange(&mut local, hero, 12);
    let view = snapshot(&mut local);
    let order = Order::Take {
        target: Target::Unit(loot),
    };
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Take {
                target: Target::Unit(crate::game::wire_id(physical_loot))
            }
        ),
        Ok(())
    );
    let context = ctx(&local, &view, &view.players[0], true);
    assert_eq!(
        context.check(None, order, false),
        Verdict::Unknown(UnknownReason::QueueState)
    );
    let stream = send(&mut local, order, 16000);
    assert!(
        !stream
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { seq: 16000, .. }))
    );
    let given = OutgoingOrder {
        seq: 16001,
        unit: Some(courier),
        order,
        queue: false,
        seen: local.tick(),
    };
    let mut stream = local
        .step(&[&[given], &[]])
        .expect("courier takes loot")
        .remove(0);
    assert!(
        !snapshot(&mut local).loot.iter().any(|item| item.id == loot),
        "the other carrier took the target before the hero's cast ended"
    );
    let mut refused = false;
    for _ in 0..64 {
        refused = stream.iter().any(|message| {
            matches!(
                message,
                ServerMsg::OrderRejected {
                    seq: 16000,
                    reason: bota_proto::RejectReason::UnknownTarget
                }
            )
        });
        if refused {
            break;
        }
        stream = local.step(&[&[], &[]]).expect("cast completes").remove(0);
    }
    assert!(
        refused,
        "admitted now, rejected on take-up after the loot disappears"
    );
}

/// The client's verdict on a buyback and the server's answer to the same order, which must be
/// the same thing: legal and carried out, or refused for the reason the client names.
fn buyback_verdict(mut local: LocalMatch, unit: Option<EntityId>) -> Verdict {
    let view = snapshot(&mut local);
    let player = view.player(SlotId(0)).expect("player");
    let verdict = ctx(&local, &view, player, true).check(unit, Order::Buyback, false);
    let given = OutgoingOrder {
        seq: 1000,
        unit,
        order: Order::Buyback,
        queue: false,
        seen: local.tick(),
    };
    let stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    let refusal = stream.iter().find_map(|msg| match msg {
        ServerMsg::OrderRejected { seq: 1000, reason } => Some(*reason),
        _ => None,
    });
    let served = refusal.map_or(Verdict::Legal, Verdict::Illegal);
    assert_eq!(verdict, served, "the client's verdict against the server's");
    verdict
}

#[test]
fn order_legality_buyback_is_proven_from_the_seats_own_row_in_every_state() {
    use bota_proto::RejectReason;
    let (mut local, _) = base_on(
        HeroId::SHADOW_FIEND,
        bota_core::DEMO_ID,
        bota_proto::RulePreset::Default,
    );
    let mut seq = 5000;
    let mut cheat = |local: &mut LocalMatch, cheat: Cheat| {
        seq += 1;
        let stream = send(local, Order::Cheat { cheat }, seq);
        assert!(!is_rejected(&stream), "{cheat:?}");
    };
    cheat(&mut local, Cheat::Gold { amount: 5_000 });
    assert_eq!(
        buyback_verdict(local.clone(), None),
        Verdict::Illegal(RejectReason::HeroAlive)
    );
    let mut rising = local.clone();
    cheat(
        &mut rising,
        Cheat::Item {
            item: ItemId::AEGIS,
        },
    );
    cheat(&mut rising, Cheat::Suicide);
    assert_eq!(
        buyback_verdict(rising, None),
        Verdict::Illegal(RejectReason::HeroAlive),
        "rising by the Aegis"
    );
    let courier = {
        let entity = local.world().seats[0].courier.expect("a courier");
        local.handle_of(0, entity).expect("told of it")
    };
    cheat(&mut local, Cheat::Suicide);
    assert_eq!(buyback_verdict(local.clone(), None), Verdict::Legal);
    assert_eq!(
        buyback_verdict(local.clone(), Some(courier)),
        Verdict::Illegal(RejectReason::NotAHero)
    );
    let mut poor = local.clone();
    cheat(&mut poor, Cheat::Gold { amount: -1_000_000 });
    assert_eq!(
        buyback_verdict(poor, None),
        Verdict::Illegal(RejectReason::NotEnoughGold)
    );
    send(&mut local, Order::Buyback, 9000);
    cheat(&mut local, Cheat::Suicide);
    assert_eq!(
        buyback_verdict(local, None),
        Verdict::Illegal(RejectReason::OnCooldown)
    );
}

#[test]
fn order_legality_does_not_refuse_orders_to_a_created_hero_in_a_cheat_match() {
    use bota_core::{DEMO_ID, hero_demo_rules, rules};
    use bota_proto::{RejectReason, UnitKind};

    let cfg = crate::game::MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: true,
        ..super::support::config()
    };
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let mut seq = 1u32;
    let mut give = |local: &mut LocalMatch, order: Order| {
        seq += 1;
        let given = OutgoingOrder {
            seq,
            unit: None,
            order,
            queue: false,
            seen: local.tick(),
        };
        let stream = local.step(&[&[given]]).expect("step").remove(0);
        assert!(!is_rejected(&stream), "setup {order:?} refused");
    };
    give(
        &mut local,
        Order::Cheat {
            cheat: Cheat::AllVision { on: true },
        },
    );
    give(
        &mut local,
        Order::Cheat {
            cheat: Cheat::CreateHero {
                hero: HeroId::PUDGE,
                enemy: true,
                at: rules::DEMO_LANE_CORNERS[1],
            },
        },
    );
    let view = snapshot(&mut local);
    let created = view
        .player(SlotId(1))
        .and_then(|row| row.unit)
        .expect("created Pudge handle");
    let player = view.player(SlotId(0)).expect("player 0");

    // In a cheat match, the player is told the created hero it may drive, so its orders to it
    // are judged as to its own hero, and the server accepts them.
    // A cheat is the giver's own, so its verdict is the giver's, not the hero's.
    for (order, expected) in [
        (
            Order::Move {
                target: Target::Pos(rules::DEMO_LANE_CORNERS[2]),
            },
            Verdict::Legal,
        ),
        (
            Order::Buy {
                item: ItemId::BLINK_DAGGER,
            },
            Verdict::Legal,
        ),
        (
            Order::Cheat {
                cheat: Cheat::Levels { count: 1 },
            },
            Verdict::Unknown(UnknownReason::HiddenState),
        ),
    ] {
        let verdict = ctx(&local, &view, player, true).check(Some(created), order, false);
        assert_eq!(
            verdict, expected,
            "cheats on: {order:?} to the created hero the player drives"
        );
        // Confirm the server actually accepts the order.
        let mut probe = local.clone();
        let given = OutgoingOrder {
            seq: 9000,
            unit: Some(created),
            order,
            queue: false,
            seen: probe.tick(),
        };
        let stream = probe.step(&[&[given]]).expect("step").remove(0);
        assert!(
            !is_rejected(&stream),
            "server accepted {order:?} to created hero"
        );
    }

    // Without cheats, the same other-owned hero is still proven Illegal(NotYourUnit).
    assert_eq!(
        ctx(&local, &view, player, false).check(
            Some(created),
            Order::Move {
                target: Target::None,
            },
            false,
        ),
        Verdict::Illegal(RejectReason::NotYourUnit)
    );

    // Even with cheats on, an unowned unit (tower) is still proven Illegal(NotYourUnit).
    let tower = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower)
        .expect("a tower")
        .id;
    assert_eq!(
        ctx(&local, &view, player, true).check(
            Some(tower),
            Order::Move {
                target: Target::None,
            },
            false,
        ),
        Verdict::Illegal(RejectReason::NotYourUnit)
    );
}

#[test]
fn order_legality_allows_free_purchases_on_the_hero_demo_map_at_zero_gold() {
    use bota_core::{DEMO_ID, hero_demo_rules};
    use bota_proto::Team;

    let cfg = crate::game::MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: true,
        ..super::support::config()
    };
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let home = bota_core::fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    for (seq, cheat) in [
        (1, Cheat::Gold { amount: -10_000 }),
        (2, Cheat::Teleport { at: home }),
    ] {
        let given = OutgoingOrder {
            seq,
            unit: None,
            order: Order::Cheat { cheat },
            queue: false,
            seen: local.tick(),
        };
        let stream = local.step(&[&[given]]).expect("step").remove(0);
        assert!(!is_rejected(&stream), "setup {cheat:?} refused");
    }
    let view = snapshot(&mut local);
    let player = view.player(SlotId(0)).expect("player 0");
    assert_eq!(player.gold, Some(0), "player has zero gold");
    let order = Order::Buy {
        item: ItemId::BLINK_DAGGER,
    };
    let verdict = ctx(&local, &view, player, true).check(None, order, false);
    assert_eq!(
        verdict,
        Verdict::Legal,
        "free purchases on Hero Demo map must be Legal even at 0 gold"
    );
    // Confirm the server accepts the free purchase.
    let given = OutgoingOrder {
        seq: 100,
        unit: None,
        order,
        queue: false,
        seen: local.tick(),
    };
    let stream = local.step(&[&[given]]).expect("step").remove(0);
    assert!(
        !is_rejected(&stream),
        "server accepted free Blink Dagger purchase at 0 gold"
    );
}

#[test]
fn order_legality_refuses_panel_cheats_on_own_dead_hero_with_hero_dead() {
    use bota_core::{DEMO_ID, hero_demo_rules};
    use bota_proto::RejectReason;

    let cfg = crate::game::MatchConfig {
        map: DEMO_ID,
        rules: hero_demo_rules(map_of(DEMO_ID)),
        cheats: true,
        ..super::support::config()
    };
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let given = OutgoingOrder {
        seq: 1,
        unit: None,
        order: Order::Cheat {
            cheat: Cheat::Suicide,
        },
        queue: false,
        seen: local.tick(),
    };
    let _ = local.step(&[&[given]]).expect("step");
    let view = snapshot(&mut local);
    let player = view.player(SlotId(0)).expect("player 0");
    assert!(player.respawn_left > 0, "own hero lies dead");
    for cheat in [
        Cheat::RemoveHero,
        Cheat::MaxAbilities,
        Cheat::UnlearnAbilities,
    ] {
        let verdict = ctx(&local, &view, player, true).check(None, Order::Cheat { cheat }, false);
        assert_eq!(
            verdict,
            Verdict::Illegal(RejectReason::HeroDead),
            "own dead hero must refuse {cheat:?} with HeroDead"
        );
    }
}

#[test]
fn a_use_waiting_behind_an_identical_items_cast_point_is_not_reserved_off_cooldown() {
    use bota_client_core::order_legality::Reservations;
    use bota_client_core::order_legality::pseudo_queue::PseudoQueue;
    use bota_client_core::{ControlledUnit, IssuedOrder};
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let tick = local.tick();
    let bag = local.world_mut().inventory.get_mut(hero).expect("bag");
    for slot in [0, 1] {
        bag.slots[slot] = crate::game::ItemStack::bought(ItemId::BLOOD_GRENADE, SlotId(0), tick);
    }
    let at = local.world().transform.get(hero).expect("hero").pos + Vec2::from_ints(300, 0);
    super::hero_harness::face_toward(local.world_mut(), hero, at);
    let throw = |slot| Order::Use {
        slot: ItemSlot(slot),
        target: Target::Pos(at),
    };
    let hero_view = |view: &WorldView| {
        view.units
            .iter()
            .find(|unit| Some(unit.id) == view.players[0].unit)
            .expect("hero")
            .clone()
    };
    let mut ledger = PseudoQueue::default();
    let view = snapshot(&mut local);
    ledger.give(
        300,
        IssuedOrder::hero(throw(1)),
        view.tick,
        &hero_view(&view),
    );
    let stream = send(&mut local, throw(1), 300);
    assert!(!is_rejected(&stream), "the first grenade is thrown");
    let view = snapshot(&mut local);
    let body = hero_view(&view);
    ledger.observe(Some(&body), None);
    assert!(body.cast.is_some(), "the throw stands in its cast point");
    let other = body.items[0].as_ref().expect("the other grenade");
    assert_eq!(
        other.cooldown_left, 0,
        "the other stack shows no cooldown yet"
    );
    let owing = Reservations::of(&body, ledger.owed(ControlledUnit::Hero));
    let reserved = owing.allows_use(body.mana, ItemSlot(0), other);
    let mut stream = send(&mut local, throw(0), 301);
    let mut refusal = None;
    for _ in 0..64 {
        refusal = stream.iter().find_map(|msg| match msg {
            ServerMsg::OrderRejected { seq: 301, reason } => Some(*reason),
            _ => None,
        });
        if refusal.is_some() {
            break;
        }
        stream = local.step(&[&[], &[]]).expect("cast completes").remove(0);
    }
    assert_eq!(
        refusal,
        Some(bota_proto::RejectReason::OnCooldown),
        "identical items share the cooldown the throw ahead starts"
    );
    assert!(
        !reserved,
        "a use waiting behind an identical item's cast cannot be reserved off cooldown"
    );
}

/// The state an evaluation met: Wraith Band's recipe in the hero's bag, its Slippers in the stash
/// and its Circlet on the seat's dead courier. The server counts the dead courier's bag toward the
/// recipe, so a Buy of the band buys nothing; the seat is told that bag, so the client's admission
/// says so too. The verdict reads one restated snapshot and nothing before it: what a seat that
/// reconnects in this state is first told.
#[test]
fn a_dead_couriers_bag_counts_toward_a_purchase_for_the_client_as_for_the_server() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let courier = local.world().seats[0].courier.expect("courier");
    let bought = |item, tick| crate::game::ItemStack::bought(item, SlotId(0), tick).expect("item");
    let tick = local.tick();
    let world = local.world_mut();
    world.seats[0].gold = 2_000;
    let bag = world.inventory.get_mut(hero).expect("hero bag");
    let free = bag.slots[..bota_core::rules::INVENTORY_SLOTS]
        .iter()
        .position(Option::is_none)
        .expect("a free bag slot");
    bag.slots[free] = Some(bought(ItemId::RECIPE_WRAITH_BAND, tick));
    world.seats[0].stash.slots[0] = Some(bought(ItemId::SLIPPERS, tick));
    world.inventory.get_mut(courier).expect("courier bag").slots[0] =
        Some(bought(ItemId::CIRCLET, tick));
    world.kill_by_hp_removal(hero, courier);
    assert!(!local.world().alive(courier));
    let view = snapshot(&mut local);
    let told = view.players[0]
        .courier_bag
        .as_ref()
        .expect("the dead courier's bag");
    assert_eq!(told[0].as_ref().map(|item| item.id), Some(ItemId::CIRCLET));
    let other_side = local
        .restate()
        .remove(1)
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::Snapshot { view } => Some(view),
            _ => None,
        });
    assert_eq!(
        other_side.expect("the other seat's snapshot").players[0].courier_bag,
        None,
        "the other side is told nothing of it"
    );
    let buy = Order::Buy {
        item: ItemId::WRAITH_BAND,
    };
    assert_eq!(
        compare(local.clone(), buy, false),
        Verdict::Illegal(bota_proto::RejectReason::NothingToBuy)
    );
    assert!(bota_client_core::held_items(&view, &view.players[0]).contains(&ItemId::CIRCLET));
}

fn projected_cast(
    local: &mut LocalMatch,
    hero: Entity,
    ability: bota_proto::AbilityId,
    target: Target,
) -> Order {
    let view = snapshot(local);
    let handle = local.handle_of(0, hero).expect("caster handle");
    let unit = view
        .units
        .iter()
        .find(|unit| unit.id == handle)
        .expect("caster");
    let slot = unit
        .abilities
        .iter()
        .position(|held| held.id == ability)
        .expect("cast slot");
    assert!(
        unit.abilities[slot].level.is_some_and(|level| level > 0),
        "{ability:?} must be learned"
    );
    Order::Cast {
        slot: AbilitySlot(slot as u8),
        target,
    }
}

#[test]
fn order_legality_allows_scepter_enrage_while_stunned() {
    use bota_proto::AbilityId;

    for scepter in [false, true] {
        let (mut local, ursa) = base(HeroId::URSA);
        if scepter {
            assert!(
                local
                    .world_mut()
                    .grant_upgrade_on(ursa, bota_core::HeroUpgrade::Scepter)
            );
        }
        local.world_mut().put_modifier(
            ursa,
            Modifier::new(ModifierKind::Stunned, None, None, Some(90)),
        );
        local.world_mut().settle();
        let cast = projected_cast(&mut local, ursa, AbilityId::URSA_ENRAGE, Target::None);
        assert_eq!(compare(local, cast, false).is_illegal(), !scepter);
    }
}

#[test]
fn order_legality_allows_blood_magic_to_pay_item_costs_with_health() {
    use super::support::hand_item;

    for item in [
        ItemId::TOWN_PORTAL_SCROLL,
        bota_core::item_by_key("item_black_king_bar").expect("Black King Bar"),
        ItemId::FORCE_STAFF,
        ItemId::DAGON,
    ] {
        let (mut local, huskar) = base(HeroId::HUSKAR);
        let enemy = local.hero_of(1).expect("enemy");
        local
            .world_mut()
            .transform
            .get_mut(huskar)
            .expect("Huskar position")
            .pos = Vec2::from_ints(8000, 8000);
        local
            .world_mut()
            .transform
            .get_mut(enemy)
            .expect("enemy position")
            .pos = Vec2::from_ints(8200, 8000);
        let slot = if item == ItemId::TOWN_PORTAL_SCROLL {
            ItemSlot::TOWN_PORTAL
        } else {
            hand_item(local.world_mut(), huskar, item, 0);
            ItemSlot(0)
        };
        local.world_mut().settle();
        let view = snapshot(&mut local);
        let body_id = local.handle_of(0, huskar).expect("Huskar handle");
        let target = match item {
            ItemId::FORCE_STAFF => Target::Unit(body_id),
            ItemId::DAGON => Target::Unit(local.handle_of(0, enemy).expect("enemy handle")),
            _ => Target::None,
        };
        let body = view
            .units
            .iter()
            .find(|unit| unit.id == body_id)
            .expect("Huskar");
        assert_eq!(body.mana, 0);
        assert!(
            bota_client_core::order_legality::item_in(body, slot)
                .expect("item")
                .mana_cost
                > 0
        );
        let order = Order::Use { slot, target };
        assert!(bota_client_core::order_legality::order_mana_is_affordable(
            body,
            &Default::default(),
            order
        ));
        assert!(!compare(local, order, false).is_illegal());
    }
}

#[test]
fn order_legality_allows_shard_overload_as_an_active_cast() {
    use bota_proto::AbilityId;

    for shard in [false, true] {
        let (mut local, storm) = base(HeroId::STORM_SPIRIT);
        if shard {
            assert!(
                local
                    .world_mut()
                    .grant_upgrade_on(storm, bota_core::HeroUpgrade::Shard)
            );
        }
        local.world_mut().settle();
        let cast = projected_cast(&mut local, storm, AbilityId::OVERLOAD, Target::None);
        assert_eq!(compare(local, cast, false).is_illegal(), !shard);
    }
}

#[test]
fn order_legality_allows_no_target_for_scepter_electric_vortex() {
    use bota_proto::AbilityId;

    for scepter in [false, true] {
        let (mut local, storm) = base(HeroId::STORM_SPIRIT);
        if scepter {
            assert!(
                local
                    .world_mut()
                    .grant_upgrade_on(storm, bota_core::HeroUpgrade::Scepter)
            );
        }
        local.world_mut().settle();
        let cast = projected_cast(&mut local, storm, AbilityId::ELECTRIC_VORTEX, Target::None);
        assert_eq!(compare(local, cast, false).is_illegal(), !scepter);
    }
}

#[test]
fn order_legality_allows_travel_boots_to_target_creeps_and_upgraded_boots_to_target_heroes() {
    use super::hero_harness::{give_item, spawn_seated};
    use bota_proto::Team;

    #[derive(Clone, Copy)]
    enum TargetKind {
        Creep,
        AllyHero,
        AllyIllusion,
    }

    for boots in [ItemId::TRAVEL_BOOTS, ItemId::TRAVEL_BOOTS_2] {
        for kind in [
            TargetKind::Creep,
            TargetKind::AllyHero,
            TargetKind::AllyIllusion,
        ] {
            let (mut local, hero) = base(HeroId::SVEN);
            let at = local.world().pos(hero).expect("hero position") + Vec2::from_ints(350, 0);
            let world = local.world_mut();
            give_item(world, hero, SlotId(0), boots);
            let target_entity = match kind {
                TargetKind::Creep => {
                    world.spawn_creep(&bota_core::MELEE_CREEP, Team::Radiant, at, 0, 0)
                }
                TargetKind::AllyHero => spawn_seated(world, 2, Team::Radiant, HeroId::LINA, at),
                TargetKind::AllyIllusion => {
                    let ally = spawn_seated(world, 2, Team::Radiant, HeroId::LINA, at);
                    world.make_rune_illusions(ally);
                    world
                        .entities
                        .iter()
                        .find(|&unit| world.illusion.get(unit).is_some_and(|ill| ill.of == ally))
                        .expect("allied illusion")
                }
            };
            world.settle();
            snapshot(&mut local);
            let target = Target::Unit(local.handle_of(0, target_entity).expect("target handle"));
            let expect_illegal =
                boots == ItemId::TRAVEL_BOOTS && !matches!(kind, TargetKind::Creep);
            assert_eq!(
                compare(
                    local,
                    Order::Use {
                        slot: ItemSlot::TOWN_PORTAL,
                        target
                    },
                    false
                )
                .is_illegal(),
                expect_illegal
            );
        }
    }
}

#[test]
fn order_legality_allows_alchemist_to_gift_a_scepter_to_an_ally() {
    use super::{hero_harness::spawn_seated, support::hand_item};

    let (mut local, alchemist) = base(HeroId::ALCHEMIST);
    let at = local.world().pos(alchemist).expect("hero position") + Vec2::from_ints(200, 0);
    let world = local.world_mut();
    let ally = spawn_seated(world, 2, bota_proto::Team::Radiant, HeroId::SVEN, at);
    hand_item(world, alchemist, bota_core::SCEPTER_ITEM, 0);
    world.settle();
    let slot = ItemSlot(0);
    snapshot(&mut local);
    let target = Target::Unit(local.handle_of(0, ally).expect("ally handle"));
    assert_eq!(
        compare(local, Order::Use { slot, target }, false),
        Verdict::Legal
    );
}

#[test]
fn a_dead_hero_can_learn_abilities_talents_and_attribute_bonuses() {
    let mut config = mid_config();
    config.picks[0].hero = HeroId::SVEN;
    let (mut local, _) = LocalMatch::new(&config, &[OrderDelay::NONE]).unwrap();
    let hero = local.hero_of(0).unwrap();
    local.world_mut().level.insert(hero, crate::game::Level(20));
    local.world_mut().seats[0].level = 20;
    local.world_mut().kill_by_hp_removal(hero, hero);
    let initial = snapshot(&mut local);
    let (position, ability) = initial.players[0]
        .kit
        .as_ref()
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .find(|(_, ability)| ability.learnable == Some(true))
        .unwrap();
    let learned_ability = ability.id;
    let initial_level = ability.level;
    for (sequence, order) in [
        Order::Learn {
            slot: AbilitySlot(position as u8),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ]
    .into_iter()
    .enumerate()
    {
        let view = snapshot(&mut local);
        let player = &view.players[0];
        assert!(player.respawn_left > 0);
        assert_eq!(
            ctx(&local, &view, player, true).check(None, order, false),
            Verdict::Legal
        );
        assert!(!is_rejected(&send(
            &mut local,
            order,
            100 + sequence as u32
        )));
    }
    let book = local.world().abilities.get(hero).unwrap();
    assert_eq!(
        book.slots
            .iter()
            .find(|held| held.id == learned_ability)
            .unwrap()
            .level,
        initial_level.unwrap() + 1
    );
    assert!(book.talents.has(TalentSlot(0)));
    assert_eq!(book.attribute_bonus, 1);
}

#[test]
fn fear_and_taunt_refuse_items_through_admission_and_execution() {
    for kind in [
        ModifierKind::Feared,
        ModifierKind::Taunted {
            effect: EffectId::BERSERKERS_CALL,
        },
    ] {
        let (mut local, hero) = base(HeroId::PUDGE);
        let foe = local.hero_of(1).unwrap();
        local
            .world_mut()
            .put_modifier(hero, Modifier::new(kind, Some(foe), None, Some(30)));
        let order = Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        };
        assert_disabled(&mut local, order);
        assert!(!local.world_mut().begin_item(hero, 0, Target::None));
    }
}

fn assert_disabled(local: &mut LocalMatch, order: Order) {
    use bota_proto::RejectReason;
    let view = snapshot(local);
    assert_eq!(
        ctx(local, &view, &view.players[0], true).check(None, order, false),
        Verdict::Illegal(RejectReason::Disabled),
        "{order:?}"
    );
    let stream = send(local, order, 101);
    assert!(
        stream.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                seq: 101,
                reason: RejectReason::Disabled,
                ..
            }
        )),
        "{order:?}: {stream:?}"
    );
}

#[test]
fn life_break_taunt_refuses_item_use_for_client_and_server() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    local.world_mut().mana.get_mut(hero).unwrap().mana = Fixed::from_int(50);
    let order = Order::Use {
        slot: ItemSlot(0),
        target: Target::None,
    };
    assert_eq!(
        local.world().validate_order(SlotId(0), None, &order),
        Ok(())
    );
    assert!(!compare(local.clone(), order, false).is_illegal());
    let caster = local.hero_of(1).unwrap();
    local.world_mut().put_modifier(
        hero,
        Modifier::new(
            ModifierKind::Taunted {
                effect: EffectId::HUSKAR_LIFE_BREAK_TAUNT,
            },
            Some(caster),
            Some(bota_proto::Inflictor::Ability(
                bota_proto::AbilityId::LIFE_BREAK,
            )),
            Some(30),
        ),
    );
    assert_disabled(&mut local, order);
}

#[test]
fn taunt_refuses_a_legal_put_and_take_for_client_and_server() {
    let (mut local, hero) = base(HeroId::PUDGE);
    let from = local.world().pos(hero).unwrap();
    let branch =
        crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), local.tick()).unwrap();
    let loot = local.world_mut().lay_loot(branch, from);
    snapshot(&mut local);
    let orders = [
        Order::Put {
            slot: ItemSlot(0),
            target: Target::None,
        },
        Order::Take {
            target: Target::Unit(local.handle_of(0, loot).unwrap()),
        },
    ];
    let caster = local.hero_of(1).unwrap();
    for order in orders {
        assert_eq!(compare(local.clone(), order, false), Verdict::Legal);
        let mut taunted = local.clone();
        taunted.world_mut().put_modifier(
            hero,
            Modifier::new(
                ModifierKind::Taunted {
                    effect: EffectId::BERSERKERS_CALL,
                },
                Some(caster),
                None,
                Some(30),
            ),
        );
        assert_disabled(&mut taunted, order);
    }
}

#[test]
fn projected_action_control_agrees_with_server_for_each_visible_control() {
    use bota_core::control::observed_control;
    let (local, hero) = base(HeroId::PUDGE);
    let caster = local.hero_of(1).unwrap();
    let visible = [
        ModifierKind::Stunned,
        ModifierKind::Feared,
        ModifierKind::Rooted,
        ModifierKind::Disarmed,
        ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        },
        ModifierKind::Taunted {
            effect: EffectId::HUSKAR_LIFE_BREAK_TAUNT,
        },
        ModifierKind::StatMod {
            effect: EffectId::POUNCE_LEASH,
            stackable: false,
            delta: bota_core::StatDelta::ZERO,
            flags: bota_core::ModFlags::LEASHED,
        },
    ];
    for modifier in std::iter::once(None).chain(visible.into_iter().map(Some)) {
        let mut local = local.clone();
        let clear = local.world().action_control(hero);
        if let Some(kind) = modifier {
            local
                .world_mut()
                .put_modifier(hero, Modifier::new(kind, Some(caster), None, Some(30)));
        }
        let authoritative = local.world().action_control(hero);
        if modifier.is_some() {
            assert_ne!(authoritative, clear, "{modifier:?}");
        }
        let view = snapshot(&mut local);
        let projected = view.unit(view.players[0].unit.unwrap()).unwrap();
        assert_eq!(observed_control(projected), authoritative, "{modifier:?}");
    }
    // The dead row projects through PlayerView and admits all three learning orders
    // in a_dead_hero_can_learn_abilities_talents_and_attribute_bonuses.
    let mut local = local;
    local.world_mut().kill_by_hp_removal(hero, hero);
    assert!(local.world().action_control(hero).dead);
    let walk = Order::Move {
        target: Target::None,
    };
    assert_eq!(
        compare(local, walk, false),
        Verdict::Illegal(bota_proto::RejectReason::HeroDead)
    );
}

fn learn_rejection(
    local: &mut LocalMatch,
    unit: Option<EntityId>,
    slot: u8,
    seq: u32,
) -> Option<bota_proto::RejectReason> {
    let given = OutgoingOrder {
        seq,
        unit,
        order: Order::Learn {
            slot: AbilitySlot(slot),
        },
        queue: false,
        seen: local.tick(),
    };
    local
        .step(&[&[given], &[]])
        .expect("step")
        .remove(0)
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::OrderRejected { seq: s, reason } if s == seq => Some(reason),
            _ => None,
        })
}

#[test]
fn server_learn_rejects_empty_hidden_cancel_and_unraisable_slots() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.picks[0].hero = HeroId::NAGA_SIREN;
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let hero = local.hero_of(0).expect("hero");

    assert_eq!(
        learn_rejection(&mut local, None, 20, 1),
        Some(bota_proto::RejectReason::EmptySlot)
    );
    assert_eq!(
        learn_rejection(&mut local, None, 5, 2),
        Some(bota_proto::RejectReason::CannotLearn)
    );

    local.world_mut().abilities.get_mut(hero).unwrap().slots[1].id = bota_proto::AbilityId::CAPTURE;
    assert_eq!(
        local.world().validate_resolved_order(
            SlotId(0),
            None,
            &Order::Learn {
                slot: AbilitySlot(1),
            },
        ),
        Err(bota_proto::RejectReason::EmptySlot)
    );
    assert_eq!(
        learn_rejection(&mut local, None, 5, 3),
        Some(bota_proto::RejectReason::EmptySlot)
    );

    local.world_mut().abilities.get_mut(hero).unwrap().slots[1].id =
        bota_proto::AbilityId::SONG_OF_THE_SIREN_CANCEL;
    assert_eq!(
        local.world().validate_resolved_order(
            SlotId(0),
            None,
            &Order::Learn {
                slot: AbilitySlot(1),
            },
        ),
        Err(bota_proto::RejectReason::CannotLearn)
    );
}

#[test]
fn learn_order_client_and_server_agree_on_illusion_and_level_gates() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.picks[0].hero = HeroId::NAGA_SIREN;
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let hero = local.hero_of(0).expect("hero");
    let ill = local
        .world_mut()
        .spawn_illusion(crate::game::IllusionSpec {
            owner: hero,
            template_unit: hero,
            pos: bota_proto::Vec2::from_ints(5200, 5000),
            facing: Default::default(),
            dealt_bp: 5_000,
            taken_bp: 20_000,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: crate::game::IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("illusion");
    local.world_mut().settle();
    let _ = snapshot(&mut local);
    let ill_handle = local.handle_of(0, ill).expect("illusion handle");
    let learn0 = Order::Learn {
        slot: AbilitySlot(0),
    };
    let learn5 = Order::Learn {
        slot: AbilitySlot(5),
    };
    assert_eq!(
        compare_for(local.clone(), Some(ill_handle), learn0, false),
        Verdict::Illegal(bota_proto::RejectReason::NotAHero)
    );
    assert_eq!(compare(local.clone(), learn0, false), Verdict::Legal);
    assert_eq!(
        compare(local, learn5, false),
        Verdict::Illegal(bota_proto::RejectReason::CannotLearn)
    );
}

fn leash_hero(local: &mut LocalMatch, hero: Entity) -> Vec2 {
    let foe = local.hero_of(1).expect("foe");
    let hero_pos = local.world().pos(hero).expect("hero pos");
    local.world_mut().put_modifier(
        hero,
        Modifier::new(
            ModifierKind::PounceLeash {
                anchor_x: hero_pos.x.raw,
                anchor_y: hero_pos.y.raw,
                radius: 300,
            },
            Some(foe),
            None,
            Some(300),
        ),
    );
    local.world_mut().settle();
    hero_pos
}

#[test]
fn visible_leash_refuses_root_disabled_ability_on_client_and_server() {
    let (mut local, hero) = base(HeroId::QUEEN_OF_PAIN);
    let hero_pos = leash_hero(&mut local, hero);
    let blink_order = Order::Cast {
        slot: AbilitySlot(1),
        target: Target::Pos(hero_pos + Vec2::from_ints(400, 0)),
    };
    let view = snapshot(&mut local);
    let unit = view.unit(view.players[0].unit.unwrap()).unwrap();
    assert_eq!(
        unit.statuses.bits & bota_proto::StatusFlags::ROOTED,
        0,
        "leash does not set StatusFlags::ROOTED on the wire"
    );
    assert_eq!(
        ctx(&local, &view, &view.players[0], true).check(None, blink_order, false),
        Verdict::Illegal(bota_proto::RejectReason::Disabled)
    );
    let stream = send(&mut local, blink_order, 777);
    assert!(
        stream.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                seq: 777,
                reason: bota_proto::RejectReason::Disabled
            }
        )),
        "server rejects root-disabled Blink while leashed: {stream:?}"
    );
}

#[test]
fn visible_leash_refuses_root_disabled_item_on_client_and_server() {
    let (mut local, hero) = base(HeroId::QUEEN_OF_PAIN);
    let granted = send(
        &mut local,
        Order::Cheat {
            cheat: Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            },
        },
        776,
    );
    assert!(!is_rejected(&granted));
    let hero_pos = leash_hero(&mut local, hero);
    let view = snapshot(&mut local);
    let unit = view.unit(view.players[0].unit.unwrap()).unwrap();
    let slot = unit
        .items
        .iter()
        .position(|item| {
            item.as_ref()
                .is_some_and(|item| item.id == ItemId::BLINK_DAGGER)
        })
        .expect("hero has Blink Dagger");
    let order = Order::Use {
        slot: ItemSlot(u8::try_from(slot).expect("item slot")),
        target: Target::Pos(hero_pos + Vec2::from_ints(400, 0)),
    };
    assert_eq!(unit.statuses.bits & bota_proto::StatusFlags::ROOTED, 0);
    assert_eq!(
        ctx(&local, &view, &view.players[0], true).check(None, order, false),
        Verdict::Illegal(bota_proto::RejectReason::Disabled)
    );
    let stream = send(&mut local, order, 777);
    assert!(
        stream.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                seq: 777,
                reason: bota_proto::RejectReason::Disabled
            }
        )),
        "server must refuse Blink Dagger while leashed: {stream:?}"
    );
}

fn ability_slot_of(local: &LocalMatch, unit: Entity, id: bota_proto::AbilityId) -> AbilitySlot {
    let book = local.world().abilities.get(unit).expect("book");
    let shown = local.world().visible_ability_slots(unit, book);
    let idx = shown
        .iter()
        .position(|&slot| book.slots[slot].id == id)
        .expect("ability present on projected HUD");
    AbilitySlot(u8::try_from(idx).expect("slot index"))
}

fn match_for_hero_with_boot(hero: HeroId, levels: u8) -> (LocalMatch, Vec<ServerMsg>, Entity) {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.picks[0].hero = hero;
    let (mut local, mut boot) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    if levels > 0 {
        let stream = send(
            &mut local,
            Order::Cheat {
                cheat: Cheat::Levels { count: levels },
            },
            1,
        );
        assert!(!is_rejected(&stream));
    }
    let hero = local.hero_of(0).expect("hero");
    (local, boot.remove(0), hero)
}

fn match_for_hero(hero: HeroId, levels: u8) -> (LocalMatch, Entity) {
    let (local, _, hero) = match_for_hero_with_boot(hero, levels);
    (local, hero)
}

fn assert_specialist_verdict(
    local: &mut LocalMatch,
    unit: Entity,
    order: Order,
    expected: Verdict,
) {
    let handle = local.handle_of(0, unit).expect("unit handle");
    let view = snapshot(local);
    let player = view.players.iter().find(|p| p.slot == SlotId(0)).unwrap();
    let client = ctx(local, &view, player, true).check(Some(handle), order, false);
    assert_eq!(client, expected, "client verdict for {order:?}");
    let server = local
        .world()
        .validate_order(SlotId(0), Some(crate::game::wire_id(unit)), &order);
    match expected {
        Verdict::Legal => assert_eq!(server, Ok(()), "server must accept {order:?}"),
        Verdict::Illegal(reason) => {
            assert_eq!(server, Err(reason), "server must reject {order:?}");
        }
        Verdict::Unknown(_) => {}
    }
}

#[test]
fn illusion_and_clone_cannot_learn() {
    // 1. Meepo clone cannot learn abilities, talents, or attribute bonus; main syncs bonus.
    let (mut local, hero) = match_for_hero(HeroId::MEEPO, 10);
    let dws = ability_slot_of(&local, hero, bota_proto::AbilityId::DIVIDED_WE_STAND);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Learn { slot: dws },
        2
    )));
    let _ = local.step(&[&[], &[]]).expect("step");
    let clone = local
        .world()
        .entities
        .iter()
        .find(|&e| {
            matches!(
                local.world().hero_body_role.get(e),
                Some(crate::game::HeroBodyRole::MeepoClone { .. })
            )
        })
        .expect("meepo clone");
    for order in [
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_specialist_verdict(
            &mut local,
            clone,
            order,
            Verdict::Illegal(RejectReason::NotAHero),
        );
    }
    assert!(!local.world_mut().learn_attribute_bonus(clone));
    assert_eq!(
        local.world().abilities.get(clone).unwrap().attribute_bonus,
        0
    );
    assert!(!is_rejected(&send(
        &mut local,
        Order::LearnAttributeBonus,
        3
    )));
    let _ = local.step(&[&[], &[]]).expect("sync clone bonus");
    assert_eq!(
        local.world().abilities.get(hero).unwrap().attribute_bonus,
        1
    );
    assert_eq!(
        local.world().abilities.get(clone).unwrap().attribute_bonus,
        1,
        "follow_main_meepo must sync attribute_bonus to clones"
    );

    // 2. Tempest Double cannot learn abilities, talents, or attribute bonus.
    let (mut local, arc) = match_for_hero(HeroId::ARC_WARDEN, 10);
    let td = ability_slot_of(&local, arc, bota_proto::AbilityId::TEMPEST_DOUBLE);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Learn { slot: td },
        2
    )));
    let pos = local.world().pos(arc).expect("arc pos") + Vec2::from_ints(150, 0);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cast {
            slot: td,
            target: Target::Pos(pos),
        },
        3,
    )));
    for _ in 0..20 {
        let _ = local.step(&[&[], &[]]).expect("step");
    }
    let double = local
        .world()
        .entities
        .iter()
        .find(|&e| {
            matches!(
                local.world().hero_body_role.get(e),
                Some(crate::game::HeroBodyRole::TempestDouble { .. })
            )
        })
        .expect("tempest double");
    for order in [
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_specialist_verdict(
            &mut local,
            double,
            order,
            Verdict::Illegal(RejectReason::NotAHero),
        );
    }

    // 3. Illusion cannot learn abilities (even out-of-bounds slots), talents, or attribute bonus.
    let (mut local, sf) = match_for_hero(HeroId::SHADOW_FIEND, 10);
    let pos = local.world().pos(sf).expect("sf pos") + Vec2::from_ints(150, 0);
    let ill = super::illusions::stand_in_illusion(local.world_mut(), sf, pos);
    let _ = local.step(&[&[], &[]]).expect("step");
    for order in [
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::Learn {
            slot: AbilitySlot(20),
        },
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
        Order::LearnAttributeBonus,
    ] {
        assert_specialist_verdict(
            &mut local,
            ill,
            order,
            Verdict::Illegal(RejectReason::NotAHero),
        );
    }
}

#[test]
fn substituted_brewmaster_rejects_orders() {
    let (mut local, hero) = match_for_hero(HeroId::BREWMASTER, 6);
    let split = ability_slot_of(&local, hero, bota_proto::AbilityId::PRIMAL_SPLIT);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Learn { slot: split },
        2
    )));
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cast {
            slot: split,
            target: Target::None,
        },
        3,
    )));
    for _ in 0..45 {
        if local.world().specialist_substituted(hero) {
            break;
        }
        let _ = local.step(&[&[], &[]]).expect("step");
    }
    assert!(
        local.world().specialist_substituted(hero),
        "Brewmaster must be substituted during Primal Split"
    );
    let target_pos = Vec2::from_ints(5000, 5000);
    let walk = Order::Move {
        target: Target::Pos(target_pos),
    };
    assert_eq!(
        local.world().validate_order(SlotId(0), None, &walk),
        Err(RejectReason::HeroDead)
    );
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Attack {
                target: Target::Pos(target_pos),
            },
        ),
        Err(RejectReason::HeroDead)
    );
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Learn {
                slot: AbilitySlot(0),
            },
        ),
        Err(RejectReason::HeroDead)
    );
    let stream = send(&mut local, walk, 50);
    assert!(
        stream.iter().any(|msg| matches!(
            msg,
            ServerMsg::OrderRejected {
                seq: 50,
                reason: RejectReason::HeroDead
            }
        )),
        "substituted Brewmaster must emit OrderRejected(HeroDead), not drop silently: {stream:?}"
    );
    // Cheats targeting None still reach the substituted hero, and Brewlings accept orders.
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Cheat {
                cheat: Cheat::Gold { amount: 100 },
            },
        ),
        Ok(())
    );
    let brewling = local
        .world()
        .entities
        .iter()
        .find(|&e| {
            matches!(
                local.world().hero_body_role.get(e),
                Some(crate::game::HeroBodyRole::PrimalSplitSpirit { .. })
            )
        })
        .expect("brewling");
    let brewling_handle = local.handle_of(0, brewling).expect("brewling handle");
    let given = OutgoingOrder {
        seq: 51,
        unit: Some(brewling_handle),
        order: walk,
        queue: false,
        seen: local.tick(),
    };
    let brew_stream = local.step(&[&[given], &[]]).expect("step").remove(0);
    assert!(!is_rejected(&brew_stream), "Brewling accepts Move");
}

#[test]
fn client_order_legality_matches_server_on_specialists() {
    // 1. Tempest Double: Sell, Swap, Put, Take(loot), Disassemble, SetCombineLock all refused,
    // and ClientSession::ingest (`own_hero_claims`) accepts a visible own Tempest Double.
    let (mut local, boot, arc) = match_for_hero_with_boot(HeroId::ARC_WARDEN, 6);
    let info = boot
        .into_iter()
        .find_map(|msg| match msg {
            ServerMsg::MatchStart { info } => Some(info),
            _ => None,
        })
        .expect("match start");
    let mut session = bota_client_core::ClientSession::seat(
        bota_client_core::MatchStatic::new(&info).expect("statics"),
        SlotId(0),
        None,
        bota_client_core::SessionOptions {
            ack: bota_client_core::AckPolicy::Never,
            ..bota_client_core::SessionOptions::default()
        },
    )
    .expect("session");
    let arcane = bota_core::item_by_key("item_arcane_boots").expect("arcane boots");
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cheat {
            cheat: Cheat::Item { item: arcane },
        },
        2,
    )));
    let td = ability_slot_of(&local, arc, bota_proto::AbilityId::TEMPEST_DOUBLE);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Learn { slot: td },
        3
    )));
    let pos = local.world().pos(arc).expect("arc pos") + Vec2::from_ints(120, 0);
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cast {
            slot: td,
            target: Target::Pos(pos),
        },
        4,
    )));
    for _ in 0..20 {
        let _ = local.step(&[&[], &[]]).expect("step");
    }
    let double = local
        .world()
        .entities
        .iter()
        .find(|&e| {
            matches!(
                local.world().hero_body_role.get(e),
                Some(crate::game::HeroBodyRole::TempestDouble { .. })
            )
        })
        .expect("tempest double");
    let loot_pos = local.world().pos(double).expect("double pos") + Vec2::from_ints(60, 0);
    let loot = local.world_mut().lay_loot(
        crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), 0).expect("branch"),
        loot_pos,
    );
    local.world_mut().settle();
    let _ = local.step(&[&[], &[]]).expect("step");
    let loot_handle = local.handle_of(0, loot).expect("loot handle");
    let loot_wire = crate::game::wire_id(loot);
    let double_handle = local.handle_of(0, double).expect("double handle");
    let view = snapshot(&mut local);
    session
        .ingest(ServerMsg::Snapshot { view: view.clone() }, &mut ())
        .expect("own_hero_claims must accept visible own Tempest Double");
    let player = view.players.iter().find(|p| p.slot == SlotId(0)).unwrap();
    let context = ctx(&local, &view, player, true);
    for (client_order, server_order, reason) in [
        (
            Order::Sell { slot: ItemSlot(0) },
            Order::Sell { slot: ItemSlot(0) },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Swap {
                from: ItemSlot(0),
                to: ItemSlot(1),
            },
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
            Order::Put {
                slot: ItemSlot(0),
                target: Target::None,
            },
            RejectReason::ItemRestricted,
        ),
        (
            Order::Take {
                target: Target::Unit(loot_handle),
            },
            Order::Take {
                target: Target::Unit(loot_wire),
            },
            RejectReason::WrongTargetKind,
        ),
        (
            Order::Disassemble { slot: ItemSlot(0) },
            Order::Disassemble { slot: ItemSlot(0) },
            RejectReason::ItemRestricted,
        ),
        (
            Order::SetCombineLock {
                slot: ItemSlot(0),
                locked: true,
            },
            Order::SetCombineLock {
                slot: ItemSlot(0),
                locked: true,
            },
            RejectReason::ItemRestricted,
        ),
    ] {
        assert_eq!(
            context.check(Some(double_handle), client_order, false),
            Verdict::Illegal(reason),
            "client TempestDouble {client_order:?}"
        );
        assert_eq!(
            local.world().validate_order(
                SlotId(0),
                Some(crate::game::wire_id(double)),
                &server_order,
            ),
            Err(reason),
            "server TempestDouble {server_order:?}"
        );
    }

    // 2. Spirit Bear: Put, Take(loot), receiving from Druid, and ally-give Tango all Legal.
    let (mut local, druid) = match_for_hero(HeroId::LONE_DRUID, 4);
    for (seq, item) in [(2, ItemId::IRON_BRANCH), (3, ItemId::TANGO)] {
        assert!(!is_rejected(&send(
            &mut local,
            Order::Cheat {
                cheat: Cheat::Item { item },
            },
            seq,
        )));
    }
    let summon = ability_slot_of(&local, druid, bota_proto::AbilityId::SPIRIT_BEAR);
    if local
        .world()
        .carried_level(druid, bota_proto::AbilityId::SPIRIT_BEAR)
        == 0
    {
        assert!(!is_rejected(&send(
            &mut local,
            Order::Learn { slot: summon },
            4,
        )));
    }
    assert!(!is_rejected(&send(
        &mut local,
        Order::Cast {
            slot: summon,
            target: Target::None,
        },
        5,
    )));
    for _ in 0..20 {
        let _ = local.step(&[&[], &[]]).expect("step");
    }
    let bear = local
        .world()
        .entities
        .iter()
        .find(|&e| {
            matches!(
                local.world().hero_body_role.get(e),
                Some(crate::game::HeroBodyRole::SpiritBear { .. })
            )
        })
        .expect("spirit bear");
    local
        .world_mut()
        .inventory
        .get_mut(bear)
        .expect("bear bag")
        .slots[0] = crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), 0);
    let loot_pos = local.world().pos(bear).expect("bear pos") + Vec2::from_ints(60, 0);
    let bear_loot = local.world_mut().lay_loot(
        crate::game::ItemStack::bought(ItemId::IRON_BRANCH, SlotId(0), 0).expect("branch"),
        loot_pos,
    );
    local.world_mut().settle();
    let _ = local.step(&[&[], &[]]).expect("step");
    let bear_handle = local.handle_of(0, bear).expect("bear handle");
    let druid_handle = local.handle_of(0, druid).expect("druid handle");
    let bear_loot_handle = local.handle_of(0, bear_loot).expect("loot handle");
    let view = snapshot(&mut local);
    let player = view.players.iter().find(|p| p.slot == SlotId(0)).unwrap();
    let context = ctx(&local, &view, player, true);
    let druid_checks = [
        (
            bear,
            bear_handle,
            Order::Put {
                slot: ItemSlot(0),
                target: Target::None,
            },
            Order::Put {
                slot: ItemSlot(0),
                target: Target::None,
            },
        ),
        (
            bear,
            bear_handle,
            Order::Put {
                slot: ItemSlot(0),
                target: Target::Unit(druid_handle),
            },
            Order::Put {
                slot: ItemSlot(0),
                target: Target::Unit(crate::game::wire_id(druid)),
            },
        ),
        (
            bear,
            bear_handle,
            Order::Take {
                target: Target::Unit(bear_loot_handle),
            },
            Order::Take {
                target: Target::Unit(crate::game::wire_id(bear_loot)),
            },
        ),
        (
            druid,
            druid_handle,
            Order::Put {
                slot: ItemSlot(0),
                target: Target::Unit(bear_handle),
            },
            Order::Put {
                slot: ItemSlot(0),
                target: Target::Unit(crate::game::wire_id(bear)),
            },
        ),
        (
            druid,
            druid_handle,
            Order::Use {
                slot: ItemSlot(1),
                target: Target::Unit(bear_handle),
            },
            Order::Use {
                slot: ItemSlot(1),
                target: Target::Unit(crate::game::wire_id(bear)),
            },
        ),
    ];
    for (unit, handle, client_order, server_order) in druid_checks {
        assert_eq!(
            context.check(Some(handle), client_order, false),
            Verdict::Legal,
            "client SpiritBear {client_order:?}"
        );
        assert_eq!(
            local.world().validate_order(
                SlotId(0),
                Some(crate::game::wire_id(unit)),
                &server_order
            ),
            Ok(()),
            "server SpiritBear {server_order:?}"
        );
    }
}

#[test]
fn grappling_claw_ground_target_is_dynamic_ground_on_client_and_tree_checked_on_server() {
    let (mut local, kez) = base(HeroId::KEZ);
    let origin = local.world().pos(kez).expect("kez pos");
    let tree_pos = origin + Vec2::from_ints(450, 0);
    let empty_pos = origin + Vec2::from_ints(100, 0);
    let expires = local.tick() + 600;
    local.world_mut().trees.plant(tree_pos, expires);
    local.world_mut().lay_passability();
    local.step(&[&[], &[]]).expect("step");

    let view = snapshot(&mut local);
    let player = view
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .expect("player");
    let context = ctx(&local, &view, player, false);
    let claw_slot = AbilitySlot(1);
    assert_eq!(
        context.check(
            None,
            Order::Cast {
                slot: claw_slot,
                target: Target::Pos(tree_pos),
            },
            false,
        ),
        Verdict::Unknown(UnknownReason::DynamicGround),
        "client OrderContext must classify Grappling Claw Target::Pos as DynamicGround"
    );
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: claw_slot,
                target: Target::Pos(tree_pos),
            },
        ),
        Ok(()),
        "server must accept Grappling Claw targeted onto a known tree"
    );
    assert_eq!(
        local.world().validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: claw_slot,
                target: Target::Pos(empty_pos),
            },
        ),
        Err(RejectReason::WrongTargetKind),
        "server must reject Grappling Claw targeted onto empty ground"
    );
}

#[test]
fn every_hero_projected_learnable_slot_is_accepted_by_order_learn() {
    for hero_def in bota_core::HEROES {
        let mut config = mid_config();
        config.picks[0].hero = hero_def.id;
        let (mut local, _) = LocalMatch::new(&config, &[OrderDelay::NONE]).unwrap();
        let hero = local.hero_of(0).unwrap();
        local.world_mut().level.insert(hero, crate::game::Level(6));
        local.world_mut().seats[0].level = 6;
        local.world_mut().settle();
        let view = snapshot(&mut local);
        let unit_id = view.players[0].unit.expect("hero unit");
        let body = view
            .units
            .iter()
            .find(|u| u.id == unit_id)
            .expect("hero body");
        for (idx, ability) in body.abilities.iter().enumerate() {
            let slot = AbilitySlot(idx as u8);
            if hero_def.id == HeroId::MORPHLING
                && ability.id == bota_proto::AbilityId::ATTRIBUTE_SHIFT_STR
            {
                assert_eq!(
                    ability.learnable,
                    Some(false),
                    "Morphling ATTRIBUTE_SHIFT_STR must never project learnable=Some(true)"
                );
            }
            if ability.learnable == Some(true) {
                assert_eq!(
                    local
                        .world()
                        .validate_order(SlotId(0), None, &Order::Learn { slot }),
                    Ok(()),
                    "hero {:?} slot {idx} ({:?}) projected learnable=Some(true) but Order::Learn rejected it",
                    hero_def.id,
                    ability.id,
                );
            }
        }
    }
}

/// A stunned caster's order for a spell its upgrades let it start while disabled, as both the
/// client and the server judge it.
fn stunned_cast(hero: HeroId, ability: bota_proto::AbilityId, upgraded: bool) -> Verdict {
    let (mut local, body) = base(hero);
    let foe = local.hero_of(1).expect("a foe");
    let world = local.world_mut();
    let book = world.abilities.get_mut(body).expect("a book");
    let entry = book.slots.iter_mut().find(|held| held.id == ability);
    entry.expect("the spell").level = 1;
    if upgraded {
        if ability == bota_proto::AbilityId::REFRACTION {
            super::hero_harness::grant_shard(world, body);
        } else {
            book.talents = book.talents.with(TalentSlot(6));
        }
    }
    world.put_modifier(
        body,
        Modifier::new(ModifierKind::Stunned, Some(foe), None, Some(90)),
    );
    world.settle();
    let slot = super::hero_harness::projected_slot(local.world(), body, ability);
    snapshot(&mut local);
    compare(
        local,
        Order::Cast {
            slot,
            target: Target::None,
        },
        false,
    )
}

#[test]
fn shard_refraction_and_strong_dispel_battle_trance_are_castable_while_stunned() {
    for (hero, ability) in [
        (HeroId::TEMPLAR_ASSASSIN, bota_proto::AbilityId::REFRACTION),
        (HeroId::TROLL_WARLORD, bota_proto::AbilityId::BATTLE_TRANCE),
    ] {
        assert_eq!(
            stunned_cast(hero, ability, true),
            Verdict::Legal,
            "{ability:?}"
        );
        assert_eq!(
            stunned_cast(hero, ability, false),
            Verdict::Illegal(RejectReason::Disabled),
            "{ability:?} without its upgrade"
        );
    }
}

#[test]
fn order_legality_courier_sale_while_hero_dead_matches_server() {
    let (mut local, hero) = base(HeroId::SHADOW_FIEND);
    let courier = local.world().seats[0].courier.expect("courier");
    let id = local.handle_of(0, courier).expect("courier handle");
    assert!(local.world().at_shop(courier));
    let circlet = ItemId::CIRCLET;
    let branch = ItemId::IRON_BRANCH;
    let pre_fall_tick = local.tick();
    local.world_mut().seats[0].stash.slots[0] =
        Some(crate::game::ItemStack::bought(circlet, SlotId(0), pre_fall_tick).expect("stash"));
    local.world_mut().seats[0].stash.slots[2] =
        Some(crate::game::ItemStack::bought(branch, SlotId(0), pre_fall_tick).expect("stash"));
    let _ = local.step(&[&[], &[]]).expect("advance tick");
    local.world_mut().kill_by_hp_removal(hero, hero);
    let post_fall_tick = local.tick();
    local
        .world_mut()
        .inventory
        .get_mut(courier)
        .expect("courier bag")
        .slots[0] =
        Some(crate::game::ItemStack::bought(circlet, SlotId(0), post_fall_tick).expect("cargo"));
    local.world_mut().seats[0].stash.slots[1] =
        Some(crate::game::ItemStack::bought(circlet, SlotId(0), post_fall_tick).expect("stash"));
    local.world_mut().seats[0].stash.slots[3] =
        Some(crate::game::ItemStack::bought(branch, SlotId(0), post_fall_tick).expect("stash"));

    let stash_pre = ItemSlot(bota_core::BAG_SLOTS as u8);
    let stash_post = ItemSlot((bota_core::BAG_SLOTS + 1) as u8);
    let stash_charged_pre = ItemSlot((bota_core::BAG_SLOTS + 2) as u8);
    let stash_charged_post = ItemSlot((bota_core::BAG_SLOTS + 3) as u8);
    assert_eq!(
        compare_for(
            local.clone(),
            Some(id),
            Order::Sell { slot: stash_pre },
            false
        ),
        Verdict::Illegal(RejectReason::HeroDead),
        "pre-fall uncharged stash item must be refused as HeroDead for living courier while hero is dead"
    );
    assert_eq!(
        compare_for(
            local.clone(),
            Some(id),
            Order::Sell { slot: stash_post },
            false
        ),
        Verdict::Legal,
        "post-fall uncharged stash item stays sellable by living courier while hero is dead"
    );
    assert_eq!(
        compare_for(
            local.clone(),
            Some(id),
            Order::Sell {
                slot: stash_charged_pre
            },
            false
        ),
        Verdict::Unknown(UnknownReason::PurchaseHistory),
        "pre-fall charged stash item could be HeroDead or Unsellable (free charges)"
    );
    assert_eq!(
        compare_for(
            local.clone(),
            Some(id),
            Order::Sell {
                slot: stash_charged_post
            },
            false
        ),
        Verdict::Legal,
        "post-fall charged stash item is proven sellable by kit.sellable_slots"
    );
    assert_eq!(
        compare_for(
            local.clone(),
            Some(id),
            Order::Sell { slot: ItemSlot(0) },
            false
        ),
        Verdict::Legal,
        "living courier bag sale at shop while hero is dead is legal"
    );
    let teleport = OutgoingOrder {
        seq: 100,
        unit: Some(id),
        seen: local.tick(),
        queue: false,
        order: Order::Cheat {
            cheat: Cheat::Teleport {
                at: Vec2::from_ints(9000, 9000),
            },
        },
    };
    let stream = local.step(&[&[teleport], &[]]).expect("teleport").remove(0);
    assert!(!is_rejected(&stream));
    assert!(!local.world().at_shop(courier));
    assert_eq!(
        compare_for(local, Some(id), Order::Sell { slot: ItemSlot(0) }, false),
        Verdict::Legal,
        "away from shop, courier bag sell only marks for sale at shop"
    );
}
