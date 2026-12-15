//! Application-time refusals reach the seat stream without erasing admitted attempts from replay.

use dotaoss_core::{Catalogue, DOTA_ID, item_def};
use dotaoss_proto::{
    HeroId, ItemId, Order, OutgoingOrder, Pick, RejectReason, ReplayRecord, RulePreset, ServerMsg,
    SlotId, Team, TickMode,
};
use dotaoss_testkit::draft_match::{LocalMatch, MatchConfig, MatchSecrets};

use dotaoss_scenarios::helpers::rules;

#[test]
fn same_tick_purchases_refuse_the_second_and_record_both_attempts_in_replay() {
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
            slot: SlotId(0),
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

    let (mut local, opening) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded local match");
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
        .player(SlotId(0))
        .expect("player 0")
        .gold
        .expect("own gold");
    assert_eq!(starting_gold, 600);

    // Tick 2: submit two Boots purchases in the exact same tick (600g buys 1, refuses 2nd).
    let buy = Order::Buy {
        item: ItemId::BOOTS,
    };
    let orders = [
        OutgoingOrder {
            seq: 10,
            unit: None,
            order: buy,
            seen: dotaoss_proto::Tick::new(1),
            queue: false,
        },
        OutgoingOrder {
            seq: 11,
            unit: None,
            order: buy,
            seen: dotaoss_proto::Tick::new(1),
            queue: false,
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
    let player2 = view2.player(SlotId(0)).expect("player 0");
    assert_eq!(player2.gold, Some(starting_gold - cost));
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
    assert!(
        tick2_orders
            .iter()
            .all(|o| o.slot == SlotId(0) && o.order == buy)
    );
}
