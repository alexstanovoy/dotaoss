use super::*;
mod support {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/mod.rs"));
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
