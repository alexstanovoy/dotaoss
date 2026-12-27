//! What a client is told of the effects of Fallen Sky (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Fallen Sky goes by a name that Dota gives to none (live: modifier_item_fallen_sky_burn; dotaoss: modifier_meteor_hammer_burn)"]
fn fallen_sky_burn_has_the_name_of_dota() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(4, "item_fallen_sky", None),
        Seat::dire(HeroId::LION).east(400).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven)
        .use_neutral_on(arena_east(400))
        .until_damage_on(lion);
    s.advance(100.ms());
    let with = Some(Inflictor::Item(item("item_fallen_sky")));
    let view = s.view(lion);
    let rows = view.effects.iter().filter(|row| row.inflictor == with);
    let told = rows
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect::<Vec<_>>();
    // Live. dotaoss: the stun, and `modifier_meteor_hammer_burn`.
    assert_eq!(told, ["modifier_stunned", "modifier_item_fallen_sky_burn"]);
}

#[test]
#[ignore = "pv3 RED: Fallen Sky's descent modifier reuses modifier_manta_phase instead of Dota's key (live 7029: modifier_item_fallen_sky_land; dotaoss: modifier_manta_phase)"]
fn fallen_sky_descent_has_the_name_of_dota() {
    // Live Dota 7029 puts `modifier_item_fallen_sky_land` on the caster during the 1.0s descent;
    // dotaoss reuses `modifier_manta_phase`.
    let (mut s, [sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(4, "item_fallen_sky", None),
        Seat::dire(HeroId::LION).east(1000),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven).use_neutral_on(arena_east(400)).until_cast();
    s.advance(300.ms());
    let with = Some(Inflictor::Item(item("item_fallen_sky")));
    let told: Vec<_> = s
        .view(sven)
        .effects
        .iter()
        .filter(|row| row.inflictor == with)
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert_eq!(told, ["modifier_item_fallen_sky_land"]);
}
