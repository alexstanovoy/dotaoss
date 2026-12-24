//! What a client is told of the effects of Harpoon (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Harpoon goes by a name that Dota gives to an Echo Sabre (live: modifier_item_harpoon_slow; dotaoss: modifier_echo_sabre_debuff)"]
fn harpoon_slow_has_the_name_of_dota() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_harpoon"),
        Seat::dire(HeroId::LION).east(400).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven).use_item_on("item_harpoon", lion).until_cast();
    s.advance(500.ms());
    let told = s
        .view(lion)
        .effect_from(Inflictor::Item(item("item_harpoon")))
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    // Live. dotaoss: `modifier_echo_sabre_debuff`.
    assert_eq!(told, Some("modifier_item_harpoon_slow"));
}
