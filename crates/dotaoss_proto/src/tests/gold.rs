//! How a purse's two shares add up.

use super::fixtures::*;

#[test]
fn the_unreliable_share_is_what_the_purse_holds_beyond_the_reliable_one() {
    let mut player = player_view(0);
    player.set_gold(Some(1_000));
    player.set_reliable_gold(Some(350));
    assert_eq!(player.unreliable_gold(), Some(650));
}

#[test]
fn the_unreliable_share_is_absent_where_either_figure_is() {
    let mut player = player_view(0);
    player.set_gold(None);
    player.set_reliable_gold(Some(350));
    assert_eq!(player.unreliable_gold(), None, "no purse told");
    player.set_gold(Some(1_000));
    player.set_reliable_gold(None);
    assert_eq!(player.unreliable_gold(), None, "no share told");
}
