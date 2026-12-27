#![allow(
    clippy::float_arithmetic,
    reason = "the 30 Hz tick clock the expected seconds are derived from"
)]
//! The clocks a script reads: `DotaTime()` is the match clock less the horn, `GameTime()` and `RealTime()` count ticks.

use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::ScriptKind;
use dotaoss_proto::{Cheat, SlotId, Team};

fn think(session: &BotSession, source: &str) {
    let mut lua = support::sf_team();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "clocks",
        source.as_bytes(),
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(session).expect("think"));
}

#[test]
fn dota_time_is_negative_before_the_horn_and_counts_from_it() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let view = sessions[0].current().expect("view");
    let horn = sessions[0].statics().metadata().rules.pregame_ticks;
    assert!(
        view.tick.index() < horn.count(),
        "the match starts before the horn"
    );
    assert_eq!(view.game_tick(horn), view.tick, "no cheat moved the clock");
    let expected = (f64::from(view.tick.index()) - f64::from(horn.count())) / 30.0;
    think(
        &sessions[0],
        &format!(
            "function Think() assert(DotaTime() < 0 and math.abs(DotaTime() - {expected:?}) < 1e-9) end"
        ),
    );
}

#[test]
fn game_time_and_real_time_keep_counting_ticks_after_the_match_clock_advances() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::cheat(Cheat::SetGameTime {
            seconds: dotaoss_proto::CheatGameTime::of::<720>(),
        })],
    );
    let view = sessions[0].current().expect("view");
    let horn = sessions[0].statics().metadata().rules.pregame_ticks;
    assert_ne!(
        view.game_tick(horn),
        view.tick,
        "the match clock moved ahead of the tick"
    );
    let ticked = f64::from(view.tick.index()) / 30.0;
    think(
        &sessions[0],
        &format!(
            "function Think() assert(math.abs(GameTime() - {ticked:?}) < 1e-9 and GameTime() == RealTime(), \
             'GameTime must keep counting ticks, got ' .. GameTime()) end"
        ),
    );
}
