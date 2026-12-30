use super::*;
use crate::test_support as support;
use dotaoss_testkit::{Seat, TestServer};

#[test]
fn failed_path_callback_releases_each_slot_and_later_seats_keep_their_turn() {
    let (mut server, [first, second, _]) = TestServer::arena([
        Seat::rad(HeroId::TINY),
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::KUNKKA),
    ])
    .build_with(&dotaoss_world::KITS);
    let seats = [first, second].map(|seat| BotSeat {
        slot: SlotId::new(u8::try_from(seat.index()).expect("seat index")).expect("slot"),
        hero: seat.hero(),
    });
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    )
    .expect("team");
    let mut modules = crate::ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            br#"
        local pending, completed = false, false
        function Think()
            local bot = GetBot()
            local player = bot:GetPlayerID()
            if pending then
                assert(completed, 'the pending path was lost')
            end
            pending, completed = true, false
            local id = GeneratePath(bot:GetLocation(), Vector(20000, 20000, 0), {}, function()
                completed = true
                if player == 0 then error('path callback failed') end
            end)
            assert(id == player, 'the previous request still occupies its slot')
        end
    "#,
        )
        .expect("test pack");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let session = BotSession::new(server.session(first).clone());
    assert!(
        lua.think(&session)
            .expect("schedule paths")
            .failures
            .is_empty()
    );

    // Callback execution has its own budget. Simulate an exhausted setup budget during root cleanup.
    let limits = lua.lua.limits();
    lua.lua
        .set_limits(limits.with_fuel_per_call(0))
        .expect("setup fuel");
    server.hero(first).stop();
    let session = BotSession::new(server.session(first).clone());
    let turn = lua
        .think(&session)
        .expect("both seats can finish their turn");
    assert_eq!(turn.bots.len(), 2);
    assert_eq!(turn.failures[0].slot, seats[0].slot);
    assert_eq!(turn.failures[0].phase, "PathCallback");
    assert!(
        turn.failures[0]
            .error
            .to_string()
            .contains("path callback failed")
    );
    assert_eq!(turn.failures.len(), 3, "{:?}", turn.failures);
    for (cleanup, seat) in turn.failures[1..].iter().zip(seats) {
        assert_eq!(cleanup.slot, seat.slot);
        assert_eq!(cleanup.phase, "PathCallback");
        assert!(matches!(cleanup.error, Error::Limit(Limit::FuelPerCall)));
    }

    lua.lua.set_limits(limits).expect("restore setup fuel");
    server.hero(first).stop();
    let session = BotSession::new(server.session(first).clone());
    let turn = lua.think(&session).expect("reuse path slots");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    let state = lua.state.borrow();
    let paths = state
        .workshop_paths
        .as_ref()
        .expect("installed path callbacks");
    let rescheduled: Vec<_> = paths
        .pending
        .iter()
        .map(|path| (path.seat, path.id))
        .collect();
    assert_eq!(rescheduled, [(seats[0].slot, 0), (seats[1].slot, 1)]);
}

#[test]
fn a_teams_seats_weigh_their_modes_on_distinct_ticks_of_the_interval() {
    let waits: Vec<u32> = (0..5).map(|seat| arbitration_wait(seat, 5, None)).collect();
    assert_eq!(waits, [9, 8, 6, 4, 2]);
    let mut phases: Vec<u32> = waits.iter().map(|wait| wait % MODE_INTERVAL).collect();
    phases.sort_unstable();
    phases.dedup();
    assert_eq!(phases.len(), 5, "no two seats share a tick: {waits:?}");
    for seat in 0..5 {
        assert_eq!(arbitration_wait(seat, 5, Some(40)), MODE_INTERVAL);
    }
    assert_eq!(arbitration_wait(0, 1, None), MODE_INTERVAL);
}

#[test]
fn a_turns_capture_time_is_its_own_not_the_sum_of_every_turn_before() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = LuaTeam::new_measured(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
        true,
    )
    .expect("team");
    let earlier = 1 << 40;
    let statistics = lua.state.borrow().statistics.clone().expect("measured");
    statistics.borrow_mut().capture_ns = earlier;
    let turn = lua.think(&sessions[0]).expect("think");
    let capture = turn.statistics.expect("measured turn").capture_ns;
    assert!(
        capture < earlier,
        "{capture} carries an earlier turn's time"
    );
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[test]
fn a_replayed_draft_ends_like_a_live_one_and_never_silences_the_first_gameplay_fuel_warning() {
    for picks in [Picks::Decide, Picks::Recorded] {
        let mut lua = support::sf_team();
        lua.schedules[0].last_warning = Some(1);
        let seats = lua.finish_selection(picks).expect("finished");
        assert_eq!(seats, lua.state.borrow().seats, "{picks:?}");
        assert!(lua.state.borrow().selection_finished, "{picks:?}");
        assert_eq!(lua.schedules[0].last_warning, None, "{picks:?}");
    }
}
