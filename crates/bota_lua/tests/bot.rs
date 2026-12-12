//! Exercise the stock fallback through the same public turn interface as a native policy.
mod support;

use bota_bot::{Bot, BotRng, Commands, Turn, memory::Memory, stock::StockBot};
use bota_client_core::{ClientSession, IssuedOrder};
use bota_lua::{BotSeat, LuaTeam, SCRIPT_LIMITS};
use bota_proto::{HeroId, SlotId, Team};

fn decide(bot: &mut dyn Bot, session: &ClientSession) -> Vec<IssuedOrder> {
    let mut out = Commands::for_seats(bot.seats()).unwrap();
    bot.think(Turn {
        tick: session.current().unwrap().tick,
        sessions: &[session],
        rng: &mut BotRng::new(123),
    }, &mut out).unwrap();
    out.iter().map(|(_, order)| *order).collect()
}

#[test]
fn solo_mid_without_overrides_uses_the_native_stock_policy() {
    let (mut game, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let slot = SlotId(0);
    let mut stock = StockBot::new(vec![slot]).unwrap();
    let mut lua = LuaTeam::new(Team::Radiant, &[BotSeat{slot, hero: HeroId::SHADOW_FIEND}], SCRIPT_LIMITS, support::DEFAULT_KEYS).unwrap();
    let mut issued = false;
    for _ in 0..12 {
        let orders = decide(&mut stock, &sessions[0]);
        assert_eq!(orders, decide(&mut lua, &sessions[0]));
        assert_eq!(lua.last_turn().failure_count(), 0);
        issued |= !orders.is_empty();
        let outgoing: Vec<_> = orders.into_iter().map(|o| sessions[0].issue(o).unwrap()).collect();
        let replies = game.step(&[&outgoing, &[]]).unwrap();
        for (session, stream) in sessions.iter_mut().zip(replies) {
            support::fold(session, stream);
        }
    }
    assert!(issued);
}

#[test]
fn memory_refuses_repeated_missing_and_foreign_observations() {
    let (mut game, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut memory = Memory::new();
    let hero = sessions[0].own_hero().unwrap();
    let seen = (sessions[0].current().unwrap().tick, hero.pos);
    memory.observe(&sessions[0]).unwrap();
    assert_eq!(memory.last_seen(hero.id), Some(seen));
    let repeated = "repeated or missing bot turn";
    assert_eq!(memory.observe(&sessions[0]).err().unwrap().0, repeated);
    assert_eq!(memory.observe(&sessions[1]).err().unwrap().0, "bot seat or match changed");
    for _ in 0..2 {
        let replies = game.step(&[&[], &[]]).unwrap();
        for (session, stream) in sessions.iter_mut().zip(replies) {
            support::fold(session, stream);
        }
    }
    assert_eq!(memory.observe(&sessions[0]).err().unwrap().0, repeated);
}
