use super::*;
use crate::test_support as support;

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
            slot: SlotId(0),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        Keys {
            hash: [17, 19],
            random: 23,
        },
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
