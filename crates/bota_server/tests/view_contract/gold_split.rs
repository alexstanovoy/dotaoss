//! Gold told as Dota's gold tooltip splits it, as the match is played: the purse, the reliable
//! share of it that passive income and the like fill, and the unreliable rest, which a
//! purchase spends first and a death takes from.

use bota_core::{passive_gold_by, rules};
use bota_proto::{Cheat, DamageKind, ItemId, Order, PlayerView};

use crate::recorded::{Recorded, player_of};

/// The purse of the Radiant seat as its own session was last told it.
fn purse(played: &Recorded) -> PlayerView {
    player_of(&played.radiant_view(), 0).clone()
}

fn split(played: &Recorded) -> (i32, i32, i32) {
    let own = purse(played);
    (
        own.gold.expect("its own gold"),
        own.reliable_gold.expect("its own reliable gold"),
        own.unreliable_gold().expect("its own unreliable gold"),
    )
}

#[test]
fn the_purse_splits_into_reliable_and_unreliable_through_income_a_purchase_and_a_death() {
    let mut played = Recorded::new();
    assert_eq!(
        split(&played),
        (rules::STARTING_GOLD, 0, rules::STARTING_GOLD),
        "the starting gold is unreliable"
    );

    played.cheat(Cheat::Gold { amount: 400 });
    assert_eq!(
        split(&played),
        (rules::STARTING_GOLD + 400, 0, rules::STARTING_GOLD + 400),
        "scripted gold is unreliable"
    );

    let horn = played.local.world().schedule().horn;
    while played.local.world().clock() < horn + 20 * 30 {
        played.step();
    }
    let since = played.local.world().clock() - horn;
    let income = passive_gold_by(since);
    assert!(income > 0, "thirty awards have fallen");
    assert_eq!(
        split(&played),
        (
            rules::STARTING_GOLD + 400 + income,
            income,
            rules::STARTING_GOLD + 400
        ),
        "passive income is reliable"
    );

    played.order(
        0,
        Order::Buy {
            item: ItemId::BOOTS,
        },
    );
    let boots = 500;
    let (gold, reliable, unreliable) = split(&played);
    assert_eq!(
        reliable,
        passive_gold_by(played.local.world().clock() - horn)
    );
    assert_eq!(
        unreliable,
        rules::STARTING_GOLD + 400 - boots,
        "a purchase spends the unreliable gold first"
    );
    assert_eq!(gold, reliable + unreliable);

    let worth = purse(&played).current_net_worth.expect("its own net worth");
    let lost = (worth / rules::DEATH_GOLD_LOSS_SHARE).min(unreliable);
    assert!(lost > 0, "a hero with gold and boots loses some");
    let (victim, killer) = (played.hero(0), played.hero(1));
    played
        .local
        .world_mut()
        .push_hit(Some(killer), victim, 100_000, DamageKind::Pure, None);
    played.step();
    assert!(played.local.world().seats[0].dead(), "the hero fell");
    let (gold_after, reliable_after, unreliable_after) = split(&played);
    assert_eq!(
        (reliable_after, unreliable_after),
        (
            passive_gold_by(played.local.world().clock() - horn),
            unreliable - lost
        ),
        "a death takes the unreliable gold alone"
    );
    assert_eq!(gold_after, reliable_after + unreliable_after);
}

#[test]
fn a_team_replay_tells_the_split_to_its_own_side_and_hides_it_from_the_other() {
    let mut played = Recorded::new();
    played.cheat(Cheat::Gold { amount: 400 });
    let live = purse(&played);
    let tick = played.local.tick();
    let [radiant, dire] = played.team_replays().map(|views| {
        views
            .into_iter()
            .find(|view| view.tick == tick)
            .map(|view| player_of(&view, 0).clone())
            .expect("the replay holds the last tick")
    });
    assert_eq!(
        (
            radiant.gold,
            radiant.reliable_gold,
            radiant.unreliable_gold()
        ),
        (live.gold, live.reliable_gold, live.unreliable_gold()),
        "the Radiant replay tells the live purse"
    );
    assert_eq!(
        (dire.gold, dire.reliable_gold, dire.unreliable_gold()),
        (None, None, None),
        "the Dire replay tells none of it"
    );
}
