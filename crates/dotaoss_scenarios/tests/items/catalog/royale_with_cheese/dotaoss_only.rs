//! What a client is told of the effects of Royale with Cheese (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Royale with Cheese goes by a name that Dota gives to none (live: modifier_item_royale_with_cheese; dotaoss: modifier_royale_with_cheese)"]
fn royale_with_cheese_barrier_has_the_name_of_dota() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_royale_with_cheese"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven)
        .use_item("item_royale_with_cheese")
        .until_cast();
    let told = s
        .view(sven)
        .effect_from(Inflictor::Item(item("item_royale_with_cheese")))
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    // Live. dotaoss: `modifier_royale_with_cheese`.
    assert_eq!(told, Some("modifier_item_royale_with_cheese"));
}
