use crate::support;

use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::native::{NativeConfig, NativeError, NativeTeam};
use dotaoss_lua::{BotSeat, Limits, ModuleBank};
use dotaoss_proto::{HeroId, Order, SlotId, Team};

fn config() -> NativeConfig {
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.think_timeout = Duration::from_secs(10);
    config
}

fn modules() -> ModuleBank {
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .insert("bots/bot_nevermore", include_bytes!("../scripts/duel.lua"))
        .expect("script");
    modules
}

#[test]
fn native_worker_plays_shadow_fiend_to_match_over_through_real_orders() {
    let mut lua = NativeTeam::new(config(), modules()).expect("worker");
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut sent = 0;
    let mut winner = None;
    for _ in 0..dotaoss_core::SOLO_MID_TICK_CAP {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect();
        sent += orders.len();
        let opponent = crate::support::issue(
            &mut sessions[1],
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(dotaoss_proto::Vec2::from_ints(
                    9216, 9216,
                )),
            }),
        );
        let streams = local.step(&[&orders, &[opponent]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            winner = support::fold(session, stream).or(winner);
        }
        if winner.is_some() {
            break;
        }
    }
    assert!(sent > 0);
    assert!(winner.is_some());
}

#[test]
fn native_limits_above_the_script_hosts_are_refused_at_setup_field_by_field() {
    let refused = |limits: Limits| match NativeTeam::new(
        {
            let mut config = config();
            config.limits = limits;
            config
        },
        modules(),
    ) {
        Err(NativeError::Setup(message)) => message,
        Err(other) => panic!("expected a setup error, got {other:?}"),
        Ok(_) => panic!("limits above the script host's were accepted"),
    };
    let cap = dotaoss_lua::SCRIPT_LIMITS;
    let above = cap.with_function_upvalues(cap.function_upvalues + 1);
    assert_eq!(
        refused(above),
        "native limits may only reduce the script host limits"
    );
    // At the cap, and below it, the worker starts.
    for upvalues in [cap.function_upvalues, 60] {
        let mut accepted = config();
        accepted.limits = cap.with_function_upvalues(upvalues);
        NativeTeam::new(accepted, modules())
            .unwrap_or_else(|error| panic!("{upvalues} upvalues: {error}"));
    }
}

#[test]
fn native_workshop_think_uses_fuel_by_default() {
    let mut config = config();
    config.think_timeout = Duration::ZERO;
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .insert(
            "bots/bot_nevermore",
            b"function Think() local n=0 for i=1,1000000 do n=n+i end GetBot():Action_MoveToLocation(Vector(1,2,0)) end",
        )
        .expect("source");
    let mut worker = NativeTeam::new(config, modules).expect("worker");
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let turn = worker.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders,
        [IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9217, 9218)),
        })]
    );
}

#[test]
fn consecutive_deadlines_retire_the_worker_without_committing_orders() {
    let config = config().with_live_deadline(Duration::ZERO);
    let mut lua = NativeTeam::new(config, modules()).expect("worker");
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for tick in 0..3 {
        assert!(matches!(
            lua.think(&sessions[0]),
            Err(NativeError::Deadline)
        ));
        assert_eq!(
            lua.retired(),
            tick == 2,
            "retire only after three consecutive missed ticks"
        );
        let streams = local.step(&[&[], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert!(lua.retired());
    assert!(matches!(lua.think(&sessions[0]), Err(NativeError::Retired)));
}

#[test]
fn a_pack_without_a_takeover_loads_its_generic_mode_override() {
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.insert("bots/mode_farm_generic",b"function GetDesire() return 0.5 end function Think() assert(GetBot():GetActiveMode()==BOT_MODE_FARM) GetBot():Action_MoveToLocation(Vector(0,0,0)) end").expect("mode");
    let mut lua = NativeTeam::new(config(), modules).expect("worker");
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders,
        vec![
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9216, 9216))
            }),
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Learn {
                slot: dotaoss_proto::AbilitySlot::of::<0>()
            }),
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Buy {
                item: dotaoss_proto::ItemId::IRON_BRANCH
            }),
        ],
        "the explicit farm movement keeps the missing learning and purchase defaults"
    );
}

/// A live tick's wall budget is the one deadline of a default team; its tests run on one far longer than a loaded machine
/// can take, so that no scheduler stall reaches a verdict, and prove the budget with fuel instead.
const UNSTALLABLE_DEADLINE: Duration = Duration::from_secs(10);

#[test]
fn live_fuel_limits_leave_margin_below_the_live_tick_deadline() {
    let seats = vec![BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let default_deadline =
        NativeConfig::new(Team::Radiant, seats.clone(), support::DEFAULT_KEYS).think_timeout;
    let live = NativeConfig::new(Team::Radiant, seats, support::DEFAULT_KEYS)
        .with_live_deadline(default_deadline);
    // The whole team's turn is bounded by `fuel_per_tick`; a quantum was measured at 13 ns, and 40 ns leaves room for a
    // core three times slower. The wall clock cannot say this reliably: a loaded machine stalls any thread past 33 ms.
    assert!(
        u128::from(live.limits.fuel_per_tick) * 40 < default_deadline.as_nanos(),
        "{} fuel at 40 ns a quantum must end before the {default_deadline:?} deadline",
        live.limits.fuel_per_tick
    );
}

#[test]
fn live_deadline_keeps_four_fuel_exhausting_bots_available() {
    let seats: Vec<_> = (0..4)
        .map(|slot| BotSeat {
            slot: SlotId::new(slot * 2).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let config = NativeConfig::new(Team::Radiant, seats, support::DEFAULT_KEYS)
        .with_live_deadline(UNSTALLABLE_DEADLINE);
    let mut sources = ModuleBank::new(Limits::DEFAULT);
    sources
        .insert(
            "bots/bot_nevermore",
            b"function Think() local t={} local i=0 while true do i=i+1 t[i]={} end end",
        )
        .expect("source");
    let mut native = NativeTeam::new(config, sources).expect("worker");
    let (mut local, mut sessions) = support::local(&[
        Team::Radiant,
        Team::Dire,
        Team::Radiant,
        Team::Dire,
        Team::Radiant,
        Team::Dire,
        Team::Radiant,
    ]);
    for tick in 0..24 {
        let turn = native
            .think(&sessions[0])
            .unwrap_or_else(|error| panic!("tick {tick}: worker failure: {error}"));
        assert_eq!(
            turn.failures.len(),
            4,
            "tick {tick}: every bot ran out of fuel"
        );
        assert!(
            turn.bots.iter().all(|bot| bot.orders.is_empty()),
            "tick {tick}: a bot out of fuel commits no order"
        );
        assert!(
            !native.retired(),
            "bounded per-bot fuel exhaustion must not lose the team"
        );
        let streams = local
            .step(&[&[], &[], &[], &[], &[], &[], &[]])
            .expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert_eq!(
        native.deadline_ticks(),
        0,
        "no fuel-bounded tick missed its deadline"
    );
}
