//! Exercise the stock fallback through the same public turn interface as a native policy.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod support;

use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{Bot, BotRng, BotSession, Commands, Turn};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{BotSeat, LuaTeam, SCRIPT_LIMITS};
use dotaoss_proto::{HeroId, SlotId, Team};

fn decide(bot: &mut dyn Bot, session: &BotSession) -> Vec<IssuedOrder> {
    let mut out = Commands::for_seats(bot.seats()).unwrap();
    bot.think(
        Turn {
            tick: session.current().unwrap().tick,
            sessions: &[session],
            rng: &mut BotRng::new(123),
        },
        &mut out,
    )
    .unwrap();
    out.iter().map(|(_, order)| order.clone()).collect()
}

#[test]
fn solo_mid_without_overrides_uses_the_native_stock_policy() {
    let (mut game, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let slot = SlotId::of::<0>();
    let mut stock = StockBot::new(vec![slot]).unwrap();
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot,
            hero: HeroId::SHADOW_FIEND,
        }],
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    )
    .unwrap();
    let mut issued = false;
    for _ in 0..12 {
        let orders = decide(&mut stock, &sessions[0]);
        assert_eq!(orders, decide(&mut lua, &sessions[0]));
        assert_eq!(lua.last_turn().failure_count(), 0);
        issued |= !orders.is_empty();
        let outgoing: Vec<_> = orders
            .into_iter()
            .map(|o| crate::support::issue(&mut sessions[0], o))
            .collect();
        let replies = game.step(&[&outgoing, &[]]).unwrap();
        for (session, stream) in sessions.iter_mut().zip(replies) {
            support::fold(session, stream);
        }
    }
    assert!(issued);
}

#[test]
fn a_full_map_workshop_pack_without_overrides_shares_the_stock_teams_orders() {
    let teams = std::array::from_fn::<_, 10, _>(|i| if i < 5 { Team::Radiant } else { Team::Dire });
    let (mut game, mut sessions) = support::local_on_map(&teams, dotaoss_core::DOTA_ID);
    let slots: Vec<_> = (0..5).map(|s| SlotId::new(s).expect("slot")).collect();
    let mut stock = StockBot::new(slots.clone()).unwrap();
    let seats: Vec<_> = slots
        .iter()
        .map(|&slot| BotSeat {
            slot,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut lua =
        LuaTeam::new(Team::Radiant, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).unwrap();
    let mut bank = dotaoss_lua::ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    let mut rng = BotRng::new(7);
    for _ in 0..12 {
        let controlled: Vec<_> = sessions[..5].iter().collect();
        let mut decide = |bot: &mut dyn Bot| {
            let mut out = Commands::for_seats(&slots).unwrap();
            bot.think(
                Turn {
                    tick: controlled[0].current().unwrap().tick,
                    sessions: &controlled,
                    rng: &mut rng,
                },
                &mut out,
            )
            .unwrap();
            out.iter()
                .map(|(slot, order)| (slot, order.clone()))
                .collect::<Vec<_>>()
        };
        let orders = decide(&mut stock);
        assert_eq!(orders, decide(&mut lua));
        assert_eq!(lua.last_turn().failure_count(), 0);
        let mut outgoing = vec![Vec::new(); 10];
        for (slot, order) in orders {
            let seat = usize::from(slot.index());
            outgoing[seat].push(crate::support::issue(&mut sessions[seat], order));
        }
        let batches: Vec<_> = outgoing.iter().map(Vec::as_slice).collect();
        let streams = game.step(&batches).unwrap();
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
}
