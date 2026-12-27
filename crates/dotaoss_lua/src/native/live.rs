use super::NativeTeam;
use crate::{HookActivity, TeamTurn};
use dotaoss_bot_sdk::{BotSession, Outcome};
use dotaoss_client_sdk::{Seated, Transport};
use dotaoss_proto::AbortReason;
use std::io;

#[derive(Debug, Default)]
pub struct TeamOutcome {
    pub hook_activity: HookActivity,
    pub outcomes: Vec<Outcome>,
    pub orders_sent: u64,
    pub script_failures: u64,
    pub retired: bool,
    pub aborted: Option<AbortReason>,
    pub last_tick: Option<u32>,
}
/// Drives all joined seats of one team directly over their transports; no relay or simulation access.
pub fn play_team<T: Transport>(
    connections: Vec<(T, Seated)>,
    worker: &mut NativeTeam,
) -> io::Result<TeamOutcome> {
    play_team_recorded(connections, worker, None)
}

/// Optionally records the first seat's already-filtered stream as a compressed `.drp` replay.
pub fn play_team_recorded<T: Transport>(
    connections: Vec<(T, Seated)>,
    worker: &mut NativeTeam,
    recording: Option<&mut dotaoss_bot_sdk::play::ReplayWriter>,
) -> io::Result<TeamOutcome> {
    super::validate_seat_slots(
        &connections,
        worker.seats(),
        "connections do not match Lua seats",
        "connections name duplicate or foreign seats",
    )?;
    let mut result = TeamOutcome::default();
    let failures_before = worker.failures().accepted;
    let mut warned = false;
    let frames = worker.draft_frames();
    let played = dotaoss_bot_sdk::play::drive(
        connections,
        frames.as_deref().unwrap_or_default(),
        recording,
        |sessions, commands| {
            let newest = sessions
                .iter()
                .rev()
                .max_by_key(|session| session.current().map(|view| view.tick))
                .ok_or_else(|| io::Error::other("tick without a session"))?;
            if let Some(turn) = decide(worker, newest, (&mut result, failures_before), &mut warned)
            {
                for bot in turn.bots {
                    for line in bot.chat {
                        commands.say(bot.slot, line).map_err(io::Error::other)?;
                    }
                    for order in bot.orders {
                        commands.push(bot.slot, order).map_err(io::Error::other)?;
                    }
                    for action in bot.actions {
                        commands
                            .action(bot.slot, action)
                            .map_err(io::Error::other)?;
                    }
                }
            }
            Ok(worker.retired())
        },
    )?;
    result.outcomes = played.outcomes;
    result.orders_sent = played.orders_sent;
    result.aborted = played.aborted;
    result.last_tick = played.last_tick;
    result.retired = worker.retired();
    Ok(result)
}

fn decide(
    worker: &mut NativeTeam,
    session: &BotSession,
    (result, failures_before): (&mut TeamOutcome, u64),
    warned: &mut bool,
) -> Option<TeamTurn> {
    let tick = session.current().expect("a complete tick").tick.index();
    match worker.think(session) {
        Ok(turn) => {
            result.hook_activity += turn.hook_activity;
            result.script_failures = worker.failures().accepted - failures_before;
            for failure in &turn.failures {
                if failure.report {
                    tracing::warn!(
                        pack = "lua",
                        slot = failure.slot.index(),
                        tick,
                        suppressed_team_errors = turn.hook_activity.suppressed_team_errors,
                        suppressed_callback_errors = turn.hook_activity.suppressed_callback_errors,
                        error = ?failure.error.to_string(),
                        "lua bot turn failure"
                    );
                }
            }
            Some(turn)
        }
        Err(error) => {
            if !*warned {
                tracing::warn!(pack = "lua", tick, ?error, "lua team think failed");
                *warned = true;
            }
            None
        }
    }
}
