//! What a client is told of the effects of Meteor Hammer (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Meteor Hammer goes by a name that Dota gives to none (live: modifier_item_meteor_hammer_burn; dotaoss: modifier_meteor_hammer_burn)"]
fn meteor_hammer_burn_has_the_name_of_dota() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_meteor_hammer"),
        Seat::dire(HeroId::LION).east(400).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven)
        .use_item_on("item_meteor_hammer", arena_east(400))
        .until_damage_on(lion);
    s.advance(100.ms());
    let with = Some(Inflictor::Item(item("item_meteor_hammer")));
    let view = s.view(lion);
    let rows = view.effects.iter().filter(|row| row.inflictor == with);
    let told = rows
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect::<Vec<_>>();
    // Live. dotaoss: the stun, and `modifier_meteor_hammer_burn`.
    assert_eq!(
        told,
        ["modifier_stunned", "modifier_item_meteor_hammer_burn"]
    );
}
