use super::*;
use dotaoss_proto::{HeroId, SlotId};

const SEATS: usize = 5;
/// Module top-level work a legitimate pack may do once: about 1.5M fuel, well inside the initialization allowance and
/// far beyond what one 33 ms tick holds for fifteen chunks.
const HEAVY_TOP_LEVEL: &str = "local t = {} for i = 1, 60000 do t[i] = {i, tostring(i)} end\n";

fn heavy_pack() -> ModuleBank {
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    for (name, body) in [
        ("bots/bot_generic", "function Think() end"),
        (
            "bots/ability_item_usage_generic",
            "function AbilityUsageThink() end",
        ),
        (
            "bots/item_purchase_generic",
            "function ItemPurchaseThink() end",
        ),
    ] {
        modules
            .insert(name, format!("{HEAVY_TOP_LEVEL}{body}").as_bytes())
            .expect("pack file");
    }
    modules
}

fn five_against_five() -> (dotaoss_world::local::LocalMatch, Vec<BotSession>) {
    let heroes: Vec<HeroId> = dotaoss_core::HEROES
        .iter()
        .take(2 * SEATS)
        .map(|hero| hero.id)
        .collect();
    let picks: Vec<_> = heroes
        .iter()
        .enumerate()
        .map(|(slot, &hero)| ([Team::Radiant, Team::Dire][slot / SEATS], hero))
        .collect();
    let (local, opening) = super::support::opening_heroes(&picks, Vec::new(), MapId(0));
    (local, super::support::sessions(opening, &heroes))
}

fn radiant_config() -> NativeConfig {
    let seats = dotaoss_core::HEROES[..SEATS]
        .iter()
        .enumerate()
        .map(|(slot, hero)| BotSeat {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero: hero.id,
        })
        .collect();
    let mut config = NativeConfig::new(Team::Radiant, seats, super::support::DEFAULT_KEYS);
    config.hero_selection = HeroSelection::Fixed;
    config
}

fn step(local: &mut dotaoss_world::local::LocalMatch, sessions: &mut [BotSession]) {
    let no_orders: [&[dotaoss_proto::OutgoingOrder]; 2 * SEATS] = [&[]; 2 * SEATS];
    super::support::step_sessions(local, sessions, &no_orders);
}

/// Thinks the ticks that retire a team when each misses its deadline.
fn miss_late_ticks(
    native: &mut NativeTeam,
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [BotSession],
) {
    for _ in 0..MAX_CONSECUTIVE_LATE_TICKS {
        assert_eq!(
            native.think(&sessions[0]).err(),
            Some(NativeError::Deadline)
        );
        step(local, sessions);
    }
}

#[test]
fn ticks_spent_initializing_a_heavy_pack_do_not_retire_the_team() {
    let (mut local, mut sessions) = five_against_five();
    let config = radiant_config();
    let (requests, input) = mpsc::sync_channel(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (ready, startup) = mpsc::channel();
    let (entered, waiting) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let worker = thread::Builder::new()
        .stack_size(crate::native::WORKER_STACK_SIZE)
        .spawn(move || {
            let (mut lua, _) = build(config, heavy_pack(), Some(&input), None).expect("setup");
            ready.send(lua.initialization_signal()).expect("ready");
            let mut held = false;
            run_with_reply_hook(&mut lua, input, output, |reply| {
                assert!(reply.is_ok(), "{reply:?}");
                if !held {
                    held = true;
                    entered.send(()).expect("initialized reply");
                    blocked.recv_timeout(HANG_GUARD).expect("release reply");
                }
            });
        })
        .expect("worker");
    let initializing = startup.recv_timeout(HANG_GUARD).expect("startup");
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    native.initializing = initializing;
    // The first turn initializes all fifteen chunks; its deadline expires only once that work is done, so the turn
    // and the two after it are late however fast this machine is.
    native.after_send = Some(Box::new(move |timeout| {
        waiting
            .recv_timeout(HANG_GUARD)
            .expect("the initializing turn reaches the reply barrier");
        *timeout = Duration::ZERO;
    }));
    miss_late_ticks(&mut native, &mut local, &mut sessions);
    assert_eq!(
        native.deadline_ticks(),
        u64::from(MAX_CONSECUTIVE_LATE_TICKS)
    );
    assert!(
        !native.retired(),
        "ticks spent initializing must not count toward retirement"
    );
    release.send(()).expect("release");
    native.timeout = HANG_GUARD;
    let turn = native
        .think(&sessions[0])
        .expect("a timely turn after initialization");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(turn.bots.len(), SEATS);
    step(&mut local, &mut sessions);
    // Once initialized, late ticks count again.
    native.timeout = Duration::ZERO;
    miss_late_ticks(&mut native, &mut local, &mut sessions);
    assert!(native.retired(), "gameplay deadlines still retire the team");
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("exit");
}

/// A queued turn that starts initializing while the caller waits for it is exempt when the wait
/// times out: the flag is read when the wait ends, not before it began.
#[test]
fn a_turn_that_starts_initializing_during_a_wait_does_not_count_toward_retirement() {
    let (mut local, mut sessions) = five_against_five();
    let (requests, input) = mpsc::sync_channel(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (ready, startup) = mpsc::channel();
    let (go, gate) = mpsc::channel::<()>();
    let (entered, waiting) = mpsc::channel();
    let (release, blocked) = mpsc::channel::<()>();
    let worker = thread::Builder::new()
        .stack_size(crate::native::WORKER_STACK_SIZE)
        .spawn(move || {
            let (mut lua, _) =
                build(radiant_config(), heavy_pack(), Some(&input), None).expect("setup");
            ready.send(lua.initialization_signal()).expect("ready");
            // The first request stays queued until the caller is waiting on it.
            gate.recv_timeout(HANG_GUARD).expect("released");
            let mut held = false;
            run_with_reply_hook(&mut lua, input, output, |_| {
                if !std::mem::replace(&mut held, true) {
                    entered.send(()).expect("initialized");
                    blocked
                        .recv_timeout(HANG_GUARD)
                        .expect("released after stall");
                }
            });
        })
        .expect("worker");
    let initializing = startup.recv_timeout(HANG_GUARD).expect("startup");
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    native.initializing = initializing;
    native.after_send = Some(Box::new(|timeout| *timeout = Duration::ZERO));
    // Queued, not initializing: a late tick that counts.
    assert_eq!(
        native.think(&sessions[0]).err(),
        Some(NativeError::Deadline)
    );
    assert_eq!(native.late_ticks, 1);
    step(&mut local, &mut sessions);
    // While the caller waits, the queued turn starts and spends its initialization fuel.
    native.before_wait = Some(Box::new(move || {
        go.send(()).expect("release the queued turn");
        waiting
            .recv_timeout(HANG_GUARD)
            .expect("the turn initialized");
    }));
    assert_eq!(
        native.think(&sessions[0]).err(),
        Some(NativeError::Deadline)
    );
    assert_eq!(
        native.late_ticks, 1,
        "a tick spent initializing does not count"
    );
    release.send(()).expect("release the reply");
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("exit");
}
