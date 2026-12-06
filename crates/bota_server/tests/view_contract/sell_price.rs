//! What a sale would pay, told as the match is played: to the buyer's side through a client
//! session, never to the other side, and the same in a team replay of the match.

use bota_core::rules;
use bota_proto::{HeroId, ItemId, ItemView, Order};

use crate::recorded::{Recorded, items_of};

const BOOTS_PRICE: i32 = 500;

fn boots(view: &bota_proto::WorldView, hero: HeroId) -> ItemView {
    items_of(view, hero)
        .into_iter()
        .flatten()
        .find(|item| item.id == ItemId::BOOTS)
        .expect("the hero carries the boots")
}

/// A Shadow Fiend that bought boots, long enough ago that only the item's own ten seconds count.
fn after_the_purchase(ticks: u32) -> Recorded {
    let mut played = Recorded::new();
    for _ in 0..=rules::PREGAME_SELL_REFUND_TICKS {
        played.step();
    }
    played.order(
        0,
        Order::Buy {
            item: ItemId::BOOTS,
        },
    );
    for _ in 0..ticks {
        played.step();
    }
    played
}

#[test]
fn the_buyers_side_is_told_the_price_and_it_halves_after_ten_seconds() {
    let mut played = after_the_purchase(1);
    assert_eq!(
        boots(&played.radiant_view(), HeroId::SHADOW_FIEND).sell_price,
        Some(BOOTS_PRICE),
        "bought a tick ago"
    );
    for _ in 0..rules::SELL_REFUND_TICKS {
        played.step();
    }
    assert_eq!(
        boots(&played.radiant_view(), HeroId::SHADOW_FIEND).sell_price,
        Some(BOOTS_PRICE / 2),
        "bought ten seconds and a tick ago"
    );
}

#[test]
fn the_other_side_that_sees_the_hero_is_told_what_it_carries_but_no_price() {
    let mut played = after_the_purchase(1);
    played.stand_beside_the_radiant_hero(1);
    let seen = boots(&played.views[1], HeroId::SHADOW_FIEND);
    assert_eq!(seen.sell_price, None);
}

#[test]
fn a_team_replay_tells_the_price_to_its_own_side_as_the_live_view_did() {
    let mut played = after_the_purchase(1);
    played.stand_beside_the_radiant_hero(1);
    let live = items_of(&played.radiant_view(), HeroId::SHADOW_FIEND);
    let tick = played.local.tick();
    let [radiant, dire] = played.team_replays().map(|views| {
        views
            .into_iter()
            .find(|view| view.tick == tick)
            .map(|view| items_of(&view, HeroId::SHADOW_FIEND))
            .expect("the replay holds the last tick")
    });
    assert_eq!(radiant, live, "the Radiant replay tells the live bag");
    let seen = dire
        .into_iter()
        .flatten()
        .find(|item| item.id == ItemId::BOOTS)
        .expect("the Dire replay sees the boots");
    assert_eq!(seen.sell_price, None);
}
