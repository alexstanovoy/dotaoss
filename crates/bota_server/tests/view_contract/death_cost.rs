//! What a fall would cost a seat, told as the match is played: the gold it would take and the
//! time its hero would lie dead, to its own side through a client session and in a team replay,
//! and to nobody else; and the fall takes exactly what was told.

use bota_core::rules;
use bota_proto::{Cheat, DamageKind, PlayerView};

use crate::recorded::{Recorded, player_of};

fn own(played: &Recorded) -> PlayerView {
    player_of(&played.radiant_view(), 0).clone()
}

#[test]
fn a_fall_takes_the_gold_and_the_time_the_own_side_was_told() {
    let mut played = Recorded::new();
    played.cheat(Cheat::Gold { amount: 4_000 });
    let before = own(&played);
    let worth = before.current_net_worth.expect("its own net worth");
    let unreliable = before.unreliable_gold().expect("its own unreliable gold");
    let expected_cost = (worth / rules::DEATH_GOLD_LOSS_SHARE).min(unreliable);
    assert!(
        expected_cost > 100,
        "a hero with 4000 more gold risks over a hundred"
    );
    assert_eq!(before.death_cost, Some(expected_cost));
    assert_eq!(
        before.death_time,
        Some(rules::RESPAWN_SECONDS[0] * rules::TICKS_PER_SECOND),
        "a level one hero lies dead for the wait of its level"
    );

    let (victim, killer) = (played.hero(0), played.hero(1));
    played
        .local
        .world_mut()
        .push_hit(Some(killer), victim, 100_000, DamageKind::Pure, None);
    played.step();
    let after = own(&played);
    assert_eq!(
        before.gold.expect("gold") - after.gold.expect("gold"),
        expected_cost,
        "the fall took the told cost"
    );
    assert_eq!(
        Some(after.respawn_left),
        before.death_time,
        "and the hero lies dead for the told time"
    );
}

#[test]
fn the_other_side_is_told_neither_while_the_own_side_and_its_replay_are() {
    let mut played = Recorded::new();
    played.cheat(Cheat::Gold { amount: 4_000 });
    let live = own(&played);
    let tick = played.local.tick();
    for seat in [1, 2] {
        let player = player_of(&played.views[seat], 0);
        assert_eq!(
            (player.death_cost, player.death_time),
            (None, None),
            "seat {seat} of the Dire is told nothing of the Radiant purse"
        );
    }
    let [radiant, dire] = played.team_replays().map(|views| {
        views
            .into_iter()
            .find(|view| view.tick == tick)
            .map(|view| player_of(&view, 0).clone())
            .expect("the replay holds the last tick")
    });
    assert_eq!(
        (radiant.death_cost, radiant.death_time),
        (live.death_cost, live.death_time),
        "the Radiant replay tells what the live view told"
    );
    assert!(radiant.death_cost.is_some() && radiant.death_time.is_some());
    assert_eq!(
        (dire.death_cost, dire.death_time),
        (None, None),
        "the Dire replay tells neither"
    );
}
